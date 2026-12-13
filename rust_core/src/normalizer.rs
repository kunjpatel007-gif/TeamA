use crate::models::SymbolKind;
use crate::parser::SupportedLang;
use tree_sitter::{Node,Tree};
pub const FNV_OFFSET:u64=0xcbf29ce484222325;
pub fn fnv1a_64(bytes:&[u8],mut hash:u64)->u64{
    const PRIME:u64=0x100000001b3;
    for &b in bytes{hash^=b as u64;hash=hash.wrapping_mul(PRIME);}
    hash
}
#[derive(Debug,Clone,PartialEq,Eq)]
pub struct ExtractedSymbol{
    pub qualified_name:String,
    pub symbol_kind:SymbolKind,
    pub start_line:u32,
    pub end_line:u32,
    pub start_byte:usize,
    pub end_byte:usize,
    pub normalized_hash:u64,
    pub is_top_level_exec:bool,
    pub exec_order_index:u32,
    pub text:String,
}
fn is_comment_kind(k:&str)->bool{
    k=="comment"||k=="html_comment"
}
fn is_trailing_non_tuple_comma(n:Node)->bool{
    if(n.kind()!=","){return false;}
    let pk=n.parent().map(|p|p.kind()).unwrap_or("");
    if(pk=="tuple"||pk=="tuple_pattern"){return false;}
    match n.next_sibling(){
        None=>true,
        Some(s)=>matches!(s.kind(),")"|"]"|"}"|""),
    }
}
fn walk_hash(n:Node,src:&str,h:&mut u64){
    let k=n.kind();
    if(is_comment_kind(k)){return;}
    if(n.child_count()==0){
        if(k==";"||is_trailing_non_tuple_comma(n)){return;}
        let s=n.utf8_text(src.as_bytes()).unwrap_or("").trim();
        *h=fnv1a_64(b"(",*h);
        *h=fnv1a_64(k.as_bytes(),*h);
        *h=fnv1a_64(b":",*h);
        *h=fnv1a_64(s.as_bytes(),*h);
        *h=fnv1a_64(b")",*h);
        return;
    }
    let named=n.is_named();
    if(named){*h=fnv1a_64(b"(",*h);*h=fnv1a_64(k.as_bytes(),*h);*h=fnv1a_64(b" ",*h);}
    let mut c=n.walk();
    for ch in n.children(&mut c){walk_hash(ch,src,h);}
    if(named){*h=fnv1a_64(b")",*h);}
}
pub fn hash_subtree(node:Node,src:&str,_lang:SupportedLang)->u64{
    let mut h=FNV_OFFSET;
    walk_hash(node,src,&mut h);
    h
}
fn slice_text(n:Node,src:&str)->String{
    n.utf8_text(src.as_bytes()).unwrap_or("").to_string()
}
fn node_name(n:Node,src:&str)->Option<String>{
    n.child_by_field_name("name").and_then(|c|c.utf8_text(src.as_bytes()).ok()).map(|s|s.trim().to_string())
}
fn is_route_text(t:&str)->bool{
    let l=t.to_ascii_lowercase();
    l.contains("router.")||l.contains("app.get(")||l.contains("app.post(")||l.contains("app.put(")
        ||l.contains("app.delete(")||l.contains("app.patch(")||l.contains("@app.")||l.contains("@router.")
}
fn collect_named_tokens(n:Node,src:&str,out:&mut Vec<String>){
    if(is_comment_kind(n.kind())){return;}
    if(n.child_count()==0&&n.is_named()){
        let t=n.utf8_text(src.as_bytes()).unwrap_or("").trim();
        if(!t.is_empty()){out.push(format!("{}:{}",n.kind(),t));}
        return;
    }
    let mut c=n.walk();
    for ch in n.children(&mut c){collect_named_tokens(ch,src,out);}
}
fn canonical_import_key(n:Node,src:&str)->String{
    let mut toks=Vec::new();
    collect_named_tokens(n,src,&mut toks);
    toks.sort();
    toks.join("|")
}
fn push_sym(out:&mut Vec<ExtractedSymbol>,name:String,kind:SymbolKind,n:Node,hash_node:Node,src:&str,lang:SupportedLang,exec:bool,ord:&mut u32){
    let sline=n.start_position().row as u32+1;
    let eline=n.end_position().row as u32+1;
    let cur_ord=if(exec){let v=*ord;*ord+=1;v}
    else{
        0
    };
    out.push(ExtractedSymbol{
        qualified_name:name,
        symbol_kind:kind,
        start_line:sline,
        end_line:eline,
        start_byte:n.start_byte(),
        end_byte:n.end_byte(),
        normalized_hash:hash_subtree(hash_node,src,lang),
        is_top_level_exec:exec,
        exec_order_index:cur_ord,
        text:slice_text(n,src),
    });
}
fn extract_ts_class(cls:Node,hash_root:Node,src:&str,lang:SupportedLang,out:&mut Vec<ExtractedSymbol>,ord:&mut u32){
    let cname=node_name(cls,src).unwrap_or_else(||"default".into());
    let body=cls.child_by_field_name("body");
    let mut count=0usize;
    if let Some(b)=body{
        let mut c=b.walk();
        for ch in b.children(&mut c){
            let k=ch.kind();
            if(k=="method_signature"){continue;}
            if(k=="method_definition"){
                let raw=ch.utf8_text(src.as_bytes()).unwrap_or("").trim_start();
                let mname=node_name(ch,src).unwrap_or_else(||"method".into());
                let q=if(raw.starts_with("get ")){format!("{cname}.get:{mname}")}
                else if(raw.starts_with("set ")){format!("{cname}.set:{mname}")}
                else{
                    format!("{cname}.{mname}")
                };
                push_sym(out,q,SymbolKind::Method,ch,ch,src,lang,false,ord);
                count+=1;
            }
            else if(k=="public_field_definition"||k=="field_definition"){
                let is_fn=ch.child_by_field_name("value").is_some_and(|v|matches!(v.kind(),"arrow_function"|"function_expression"));
                if(is_fn){
                    let fname=node_name(ch,src).unwrap_or_else(||"field".into());
                    push_sym(out,format!("{cname}.{fname}"),SymbolKind::Method,ch,ch,src,lang,false,ord);
                    count+=1;
                }
            }
        }
    }
    if(count==0){push_sym(out,cname,SymbolKind::Class,hash_root,hash_root,src,lang,false,ord);}
}
fn extract_ts_node(n:Node,hash_root:Node,src:&str,lang:SupportedLang,out:&mut Vec<ExtractedSymbol>,ord:&mut u32){
    let k=n.kind();
    if(k=="function_signature"||k=="method_signature"||is_comment_kind(k)){return;}
    if(k=="export_statement"){
        if let Some(decl)=n.child_by_field_name("declaration"){extract_ts_node(decl,n,src,lang,out,ord);return;}
        let mut c=n.walk();
        for ch in n.children(&mut c){
            if(matches!(ch.kind(),"function_declaration"|"generator_function_declaration"|"class_declaration"|"abstract_class_declaration"|"arrow_function"|"function_expression"|"lexical_declaration"|"variable_declaration"|"interface_declaration"|"type_alias_declaration"|"enum_declaration")){
                extract_ts_node(ch,n,src,lang,out,ord);
                return;
            }
        }
        push_sym(out,"default".into(),SymbolKind::TopLevel,n,n,src,lang,true,ord);
        return;
    }
    if(k=="function_declaration"||k=="generator_function_declaration"){
        let name=node_name(n,src).unwrap_or_else(||"default".into());
        let kind=if(is_route_text(&slice_text(n,src))){SymbolKind::RouteHandler}else{SymbolKind::Function};
        push_sym(out,name,kind,hash_root,hash_root,src,lang,false,ord);
        return;
    }
    if(k=="arrow_function"||k=="function_expression"){
        let name=node_name(n,src).unwrap_or_else(||"default".into());
        push_sym(out,name,SymbolKind::Function,hash_root,hash_root,src,lang,false,ord);
        return;
    }
    if(k=="class_declaration"||k=="abstract_class_declaration"){extract_ts_class(n,hash_root,src,lang,out,ord);return;}
    if(k=="interface_declaration"||k=="type_alias_declaration"||k=="enum_declaration"){
        let name=node_name(n,src).unwrap_or_else(||"<type>".into());
        push_sym(out,name,SymbolKind::TopLevel,hash_root,hash_root,src,lang,false,ord);
        return;
    }
    if(k=="lexical_declaration"||k=="variable_declaration"){
        let mut c=n.walk();
        let mut found=false;
        for ch in n.children(&mut c){
            if(ch.kind()=="variable_declarator"){
                if let Some(name)=node_name(ch,src){
                    let val=ch.child_by_field_name("value");
                    let is_fn=val.is_some_and(|v|matches!(v.kind(),"arrow_function"|"function_expression"));
                    let t=slice_text(hash_root,src);
                    let kind=if(is_route_text(&t)){SymbolKind::RouteHandler}else if(is_fn){SymbolKind::Function}else{SymbolKind::TopLevel};
                    let exec=!is_fn&&kind!=SymbolKind::RouteHandler;
                    push_sym(out,name,kind,hash_root,hash_root,src,lang,exec,ord);
                    found=true;
                }
            }
        }
        if(found){return;}
    }
    let t=slice_text(hash_root,src);
    let kind=if(is_route_text(&t)){SymbolKind::RouteHandler}else{SymbolKind::TopLevel};
    push_sym(out,"<top-level>".into(),kind,hash_root,hash_root,src,lang,kind!=SymbolKind::RouteHandler,ord);
}
fn extract_py_class(cls:Node,hash_root:Node,src:&str,lang:SupportedLang,out:&mut Vec<ExtractedSymbol>,ord:&mut u32){
    let cname=node_name(cls,src).unwrap_or_else(||"Class".into());
    let mut count=0usize;
    if let Some(body)=cls.child_by_field_name("body"){
        let mut c=body.walk();
        for ch in body.children(&mut c){
            let inner=if(ch.kind()=="decorated_definition"){ch.child_by_field_name("definition")}
            else{
                Some(ch)
            };
            if let Some(fn_node)=inner{
                if(fn_node.kind()=="function_definition"){
                    let mname=node_name(fn_node,src).unwrap_or_else(||"method".into());
                    push_sym(out,format!("{cname}.{mname}"),SymbolKind::Method,ch,ch,src,lang,false,ord);
                    count+=1;
                }
            }
        }
    }
    if(count==0){push_sym(out,cname,SymbolKind::Class,hash_root,hash_root,src,lang,false,ord);}
}
fn extract_py_node(n:Node,hash_root:Node,src:&str,lang:SupportedLang,out:&mut Vec<ExtractedSymbol>,ord:&mut u32){
    let k=n.kind();
    if(is_comment_kind(k)){return;}
    if(k=="decorated_definition"){if let Some(def)=n.child_by_field_name("definition"){extract_py_node(def,n,src,lang,out,ord);return;}}
    if(k=="function_definition"){
        let name=node_name(n,src).unwrap_or_else(||"fn".into());
        let kind=if(is_route_text(&slice_text(hash_root,src))){SymbolKind::RouteHandler}else{SymbolKind::Function};
        push_sym(out,name,kind,hash_root,hash_root,src,lang,false,ord);
        return;
    }
    if(k=="class_definition"){extract_py_class(n,hash_root,src,lang,out,ord);return;}
    if(k=="expression_statement"){
        let mut c=n.walk();
        for ch in n.children(&mut c){
            if(ch.kind()=="assignment"){
                if let Some(left)=ch.child_by_field_name("left"){
                    let name=left.utf8_text(src.as_bytes()).unwrap_or("").trim().to_string();
                    if(!name.is_empty()&&!name.contains('\n')){push_sym(out,name,SymbolKind::TopLevel,hash_root,hash_root,src,lang,true,ord);return;}
                }
            }
        }
    }
    let t=slice_text(hash_root,src);
    let kind=if(is_route_text(&t)){SymbolKind::RouteHandler}else{SymbolKind::TopLevel};
    push_sym(out,"<top-level>".into(),kind,hash_root,hash_root,src,lang,kind!=SymbolKind::RouteHandler,ord);
}
pub fn extract_symbols(tree:&Tree,src:&str,lang:SupportedLang)->Vec<ExtractedSymbol>{
    let root=tree.root_node();
    let mut out=Vec::new();
    let mut imports=Vec::new();
    let mut imp_min_line=u32::MAX;
    let mut imp_max_line=0u32;
    let mut imp_min_byte=usize::MAX;
    let mut imp_max_byte=0usize;
    let mut imp_texts=Vec::new();
    let mut ord=0u32;
    let mut c=root.walk();
    for ch in root.children(&mut c){
        let k=ch.kind();
        if(is_comment_kind(k)){continue;}
        if(k=="import_statement"||k=="import_from_statement"){
            imports.push(canonical_import_key(ch,src));
            imp_min_line=imp_min_line.min(ch.start_position().row as u32+1);
            imp_max_line=imp_max_line.max(ch.end_position().row as u32+1);
            imp_min_byte=imp_min_byte.min(ch.start_byte());
            imp_max_byte=imp_max_byte.max(ch.end_byte());
            imp_texts.push(slice_text(ch,src));
            continue;
        }
        match lang{SupportedLang::Python=>extract_py_node(ch,ch,src,lang,&mut out,&mut ord),_=>extract_ts_node(ch,ch,src,lang,&mut out,&mut ord),}
    }
    if(!imports.is_empty()){
        imports.sort();
        let mut ih=FNV_OFFSET;
        for item in &imports{ih=fnv1a_64(item.as_bytes(),ih);ih=fnv1a_64(b"\n",ih);}
        out.insert(0,ExtractedSymbol{
            qualified_name:"<imports>".into(),
            symbol_kind:SymbolKind::TopLevel,
            start_line:imp_min_line,
            end_line:imp_max_line,
            start_byte:imp_min_byte,
            end_byte:imp_max_byte,
            normalized_hash:ih,
            is_top_level_exec:false,
            exec_order_index:0,
            text:imp_texts.join("\n"),
        });
    }
    out
}
#[cfg(test)]
mod tests{
    use super::*;
    use crate::parser::parse_source;
    fn sym_hash(lang:SupportedLang,code:&str,name:&str)->u64{
        let t=parse_source(lang,code).unwrap();
        let syms=extract_symbols(&t,code,lang);
        syms.into_iter().find(|s|s.qualified_name==name).unwrap().normalized_hash
    }
    #[test]
    fn distinguishes_binary_operators(){
        let h1=sym_hash(SupportedLang::TypeScript,"function calc(a:number,b:number){return a+b;}","calc");
        let h2=sym_hash(SupportedLang::TypeScript,"function calc(a:number,b:number){return a-b;}","calc");
        assert_ne!(h1,h2);
    }
    #[test]
    fn detects_python_indentation_change(){
        let c1="def f(is_admin):\n    if is_admin:\n        grant()\n";
        let c2="def f(is_admin):\n    if is_admin:\n        pass\n    grant()\n";
        assert_ne!(sym_hash(SupportedLang::Python,c1,"f"),sym_hash(SupportedLang::Python,c2,"f"));
    }
    #[test]
    fn distinguishes_python_one_tuple_from_scalar(){
        let c1="def f():\n    return (x,)\n";
        let c2="def f():\n    return (x)\n";
        assert_ne!(sym_hash(SupportedLang::Python,c1,"f"),sym_hash(SupportedLang::Python,c2,"f"));
    }
    #[test]
    fn collapses_formatting_comments_semicolons_and_import_order(){
        let c1="import {b,a} from './m';\n// hi\nexport function foo(x:number,y:number,){return x+y;}\n";
        let c2="import { a, b } from './m'\nexport function foo(\n  x: number,\n  y: number\n) {\n  return x + y\n}\n";
        let t1=parse_source(SupportedLang::TypeScript,c1).unwrap();
        let t2=parse_source(SupportedLang::TypeScript,c2).unwrap();
        let s1=extract_symbols(&t1,c1,SupportedLang::TypeScript);
        let s2=extract_symbols(&t2,c2,SupportedLang::TypeScript);
        assert_eq!(s1.len(),s2.len());
        assert_eq!(s1[0].normalized_hash,s2[0].normalized_hash);
        assert_eq!(s1[1].normalized_hash,s2[1].normalized_hash);
    }
    #[test]
    fn unwraps_exports_decorators_and_skips_ts_overloads(){
        let ts="export function f(a:string):void;\nexport function f(a:any){return a;}\nexport default ()=>{};\n";
        let t=parse_source(SupportedLang::TypeScript,ts).unwrap();
        let syms=extract_symbols(&t,ts,SupportedLang::TypeScript);
        let names:Vec<&str>=syms.iter().map(|s|s.qualified_name.as_str()).collect();
        assert_eq!(names,vec!["f","default"]);
        let py="@dataclass\nclass Foo:\n    def bar(self):\n        return 1\n";
        let tp=parse_source(SupportedLang::Python,py).unwrap();
        let psyms=extract_symbols(&tp,py,SupportedLang::Python);
        assert_eq!(psyms[0].qualified_name,"Foo.bar");
    }
}
