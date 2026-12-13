use crate::models::{BINARY_EXTENSIONS,FileChangeStatus,LOCKFILES,MAX_FILE_BYTES,MAX_PATCH_FALLBACK_BYTES,PrFileInput};
use std::path::Path;
use tree_sitter::{Language,Parser,Tree};
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub enum SupportedLang{TypeScript,Tsx,JavaScript,Python,}
#[derive(Debug,Clone,PartialEq,Eq)]
pub enum FileRoute{Ast(SupportedLang),ConfigOrInfra,UnlinkedPatch,Skip{raw_patch:Option<String>},}
pub fn detect_language(path:&str)->Option<SupportedLang>{
    let n=path.replace('\\',"/");
    let ext=Path::new(&n).extension().and_then(|e|e.to_str()).map(|e|e.to_ascii_lowercase());
    match ext.as_deref(){
        Some("ts"|"mts"|"cts")=>Some(SupportedLang::TypeScript),
        Some("tsx")=>Some(SupportedLang::Tsx),
        Some("js"|"jsx"|"cjs"|"mjs")=>Some(SupportedLang::JavaScript),
        Some("py"|"pyw")=>Some(SupportedLang::Python),
        _=>None,
    }
}
pub fn get_language(lang:SupportedLang)->Language{
    match lang{
        SupportedLang::TypeScript=>tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        SupportedLang::Tsx=>tree_sitter_typescript::LANGUAGE_TSX.into(),
        SupportedLang::JavaScript=>tree_sitter_javascript::LANGUAGE.into(),
        SupportedLang::Python=>tree_sitter_python::LANGUAGE.into(),
    }
}
pub fn parse_source(lang:SupportedLang,source:&str)->Result<Tree,String>{
    let mut p=Parser::new();
    let l=get_language(lang);
    p.set_language(&l).map_err(|e|format!("Failed to load grammar for {:?}:{e}",lang))?;
    p.parse(source,None).ok_or_else(||"Tree-sitter failed to produce a syntax tree".to_string())
}
pub fn has_fatal_parse_error(tree:&Tree)->bool{
    let r=tree.root_node();
    if(r.child_count()==0&&!r.is_error()){return false;}
    if(r.is_error()){return true;}
    let mut c=r.walk();
    let n=r.children(&mut c).filter(|x|x.is_error()||x.is_missing()).count();
    n*2>r.child_count()
}
fn capped_patch(f:&PrFileInput,limit:usize)->Option<String>{
    f.raw_patch.as_ref().filter(|p|!p.is_empty()&&p.len()<=limit).cloned()
}
pub fn classify_file(f:&PrFileInput)->FileRoute{
    let l=f.path.replace('\\',"/").to_ascii_lowercase();
    let n=l.rsplit('/').next().unwrap_or(&l);
    let is_lock=LOCKFILES.iter().any(|x|n.eq_ignore_ascii_case(x));
    let is_bin=BINARY_EXTENSIONS.iter().any(|x|l.ends_with(x));
    let is_gen=[".min.js",".min.css",".bundle.js",".g.dart",".freezed.dart"].iter().any(|x|l.ends_with(x));
    let is_ren=f.status==FileChangeStatus::Renamed&&f.base_content.as_deref().unwrap_or("").is_empty()
        &&f.head_content.as_deref().unwrap_or("").is_empty()&&f.raw_patch.as_deref().unwrap_or("").is_empty();
    if(is_lock||is_bin||is_gen||is_ren){return FileRoute::Skip{raw_patch:None};}
    if([".md",".txt",".rst",".adoc"].iter().any(|x|l.ends_with(x))){return FileRoute::Skip{raw_patch:capped_patch(f,MAX_PATCH_FALLBACK_BYTES)};}
    let is_cfg=n.starts_with(".env")||n=="dockerfile"||n=="pyproject.toml"||[".json",".yaml",".yml",".toml"].iter().any(|x|l.ends_with(x));
    if(is_cfg){return FileRoute::ConfigOrInfra;}
    let big=f.base_content.as_ref().is_some_and(|s|s.len()>MAX_FILE_BYTES)||f.head_content.as_ref().is_some_and(|s|s.len()>MAX_FILE_BYTES);
    let empty=f.base_content.is_none()&&f.head_content.is_none();
    if(big||empty){return match capped_patch(f,MAX_PATCH_FALLBACK_BYTES){Some(_)=>FileRoute::UnlinkedPatch,None=>FileRoute::Skip{raw_patch:None},};}
    match detect_language(&f.path){
        Some(lang)=>FileRoute::Ast(lang),
        None=>match capped_patch(f,MAX_PATCH_FALLBACK_BYTES){
            Some(_)=>FileRoute::UnlinkedPatch,
            None=>FileRoute::Skip{raw_patch:None},
        },
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    fn mk(path:&str,base:Option<&str>,head:Option<&str>,patch:Option<&str>)->PrFileInput{
        PrFileInput{
            path:path.into(),
            previous_path:None,
            status:FileChangeStatus::Modified,
            base_content:base.map(str::to_string),
            head_content:head.map(str::to_string),
            raw_patch:patch.map(str::to_string),
        }
    }
    #[test]
    fn detects_languages(){
        assert_eq!(detect_language("src/App.TS"),Some(SupportedLang::TypeScript));
        assert_eq!(detect_language("src/Btn.tsx"),Some(SupportedLang::Tsx));
        assert_eq!(detect_language("src/mod.mjs"),Some(SupportedLang::JavaScript));
        assert_eq!(detect_language("app/main.py"),Some(SupportedLang::Python));
        assert_eq!(detect_language("README.md"),None);
    }
    #[test]
    fn tsx_fails_under_ts_and_passes_under_tsx(){
        let code="export const Btn=()=><button>Hi</button>;";
        let t1=parse_source(SupportedLang::TypeScript,code).unwrap();
        let t2=parse_source(SupportedLang::Tsx,code).unwrap();
        assert!(t1.root_node().has_error());
        assert!(!has_fatal_parse_error(&t2));
    }
    #[test]
    fn empty_file_is_not_fatal_error(){
        let t=parse_source(SupportedLang::Python,"").unwrap();
        assert!(!has_fatal_parse_error(&t));
    }
    #[test]
    fn classifies_routes_correctly(){
        assert_eq!(classify_file(&mk("package-lock.json",Some("{}"),Some("{}"),None)),FileRoute::Skip{raw_patch:None});
        assert_eq!(classify_file(&mk("README.md",None,None,Some("@@ -1 +1 @@\n+hi"))),FileRoute::Skip{raw_patch:Some("@@ -1 +1 @@\n+hi".into())});
        assert_eq!(classify_file(&mk(".env.local",None,None,Some("+KEY=1"))),FileRoute::ConfigOrInfra);
        assert_eq!(classify_file(&mk("db/init.sql",None,None,Some("+SELECT 1;"))),FileRoute::UnlinkedPatch);
        assert_eq!(classify_file(&mk("src/a.ts",None,None,Some("+x=1"))),FileRoute::UnlinkedPatch);
        assert_eq!(classify_file(&mk("src/a.ts",Some("a"),Some("b"),None)),FileRoute::Ast(SupportedLang::TypeScript));
    }
}
