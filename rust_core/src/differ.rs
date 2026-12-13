use crate::models::{DiffCard,DiffLine,DiffLineKind,ExecutionLayer,FileChangeStatus,NoiseFileSummary,PrFileInput,SemanticHunk,SymbolChangeKind,SymbolKind};
use crate::normalizer::{extract_symbols,ExtractedSymbol};
use crate::parser::{has_fatal_parse_error,parse_source,SupportedLang};
use std::collections::{HashMap,HashSet};
pub struct FileDiffOutcome{
    pub cards:Vec<DiffCard>,
    pub card_symbols:HashMap<String,(Option<String>,Option<String>,SupportedLang)>,
    pub noise_summary:Option<NoiseFileSummary>,
    pub collapsed_noise_lines:u32,
}
fn count_raw_changed_lines(base:&str,head:&str)->u32{
    let b:Vec<&str>=base.lines().collect();
    let h:Vec<&str>=head.lines().collect();
    let l=lcs_pairs(&b,&h);
    ((b.len()-l.len())+(h.len()-l.len())).max(1) as u32
}
fn lcs_pairs(a:&[&str],b:&[&str])->Vec<(usize,usize)>{
    let n=a.len();
    let m=b.len();
    if(n==0||m==0){return Vec::new();}
    if(n*m>250_000){
        let mut res=Vec::new();
        let mut j=0usize;
        for(i,la) in a.iter().enumerate(){if(j<m&&*la==b[j]){res.push((i,j));j+=1;}}
        return res;
    }
    let mut dp=vec![0usize;(n+1)*(m+1)];
    let w=m+1;
    for i in (0..n).rev(){
        for j in (0..m).rev(){dp[i*w+j]=if(a[i]==b[j]){1+dp[(i+1)*w+(j+1)]}else{dp[(i+1)*w+j].max(dp[i*w+(j+1)])};}
    }
    let mut pairs=Vec::new();
    let mut i=0usize;
    let mut j=0usize;
    while(i<n&&j<m){if(a[i]==b[j]){pairs.push((i,j));i+=1;j+=1;}else if(dp[(i+1)*w+j]>=dp[i*w+(j+1)]){i+=1;}else{j+=1;}}
    pairs
}
pub fn diff_symbol_lines(base_text:&str,head_text:&str,old_start:u32,new_start:u32)->Vec<SemanticHunk>{
    let a:Vec<&str>=base_text.lines().collect();
    let b:Vec<&str>=head_text.lines().collect();
    let pairs=lcs_pairs(&a,&b);
    let mut lines=Vec::new();
    let mut ai=0usize;
    let mut bi=0usize;
    for(pa,pb) in pairs{
        while(ai<pa){lines.push(DiffLine{kind:DiffLineKind::Remove,old_line:Some(old_start+ai as u32),new_line:None,text:a[ai].to_string(),});ai+=1;}
        while(bi<pb){lines.push(DiffLine{kind:DiffLineKind::Add,old_line:None,new_line:Some(new_start+bi as u32),text:b[bi].to_string(),});bi+=1;}
        lines.push(DiffLine{
            kind:DiffLineKind::Context,
            old_line:Some(old_start+ai as u32),
            new_line:Some(new_start+bi as u32),
            text:b[bi].to_string(),
        });
        ai+=1;
        bi+=1;
    }
    while(ai<a.len()){
        lines.push(DiffLine{
            kind:DiffLineKind::Remove,
            old_line:Some(old_start+ai as u32),
            new_line:None,
            text:a[ai].to_string(),
        });
        ai+=1;
    }
    while(bi<b.len()){lines.push(DiffLine{kind:DiffLineKind::Add,old_line:None,new_line:Some(new_start+bi as u32),text:b[bi].to_string(),});bi+=1;}
    if(lines.is_empty()){return Vec::new();}
    vec![SemanticHunk{old_start_line:old_start,new_start_line:new_start,lines}]
}
fn single_sided_hunk(text:&str,start:u32,is_add:bool)->Vec<SemanticHunk>{
    let mut lines=Vec::new();
    for(i,l) in text.lines().enumerate(){
        let ln=start+i as u32;
        lines.push(DiffLine{
            kind:if(is_add){DiffLineKind::Add}else{DiffLineKind::Remove},
            old_line:if(is_add){None}else{Some(ln)},
            new_line:if(is_add){Some(ln)}else{None},
            text:l.to_string(),
        });
    }
    if(lines.is_empty()){return Vec::new();}
    vec![SemanticHunk{old_start_line:start,new_start_line:start,lines}]
}
fn context_hunk(text:&str,old_start:u32,new_start:u32)->Vec<SemanticHunk>{
    let mut lines=Vec::new();
    for(i,l) in text.lines().enumerate(){
        lines.push(DiffLine{
            kind:DiffLineKind::Context,
            old_line:Some(old_start+i as u32),
            new_line:Some(new_start+i as u32),
            text:l.to_string(),
        });
    }
    if(lines.is_empty()){return Vec::new();}
    vec![SemanticHunk{old_start_line:old_start,new_start_line:new_start,lines}]
}
fn parse_hunk_header(line:&str)->Option<(u32,u32)>{
    if(!line.starts_with("@@")){return None;}
    let rest=line.trim_start_matches('@').trim_start();
    let end=rest.find("@@")?;
    let hdr=rest[..end].trim();
    let mut parts=hdr.split_whitespace();
    let old_part=parts.next()?.strip_prefix('-')?;
    let new_part=parts.next()?.strip_prefix('+')?;
    let old_start=old_part.split(',').next()?.parse::<u32>().ok()?;
    let new_start=new_part.split(',').next()?.parse::<u32>().ok()?;
    Some((old_start,new_start))
}
pub fn parse_unified_patch(raw_patch:&str)->Vec<SemanticHunk>{
    let mut hunks=Vec::new();
    let mut cur:Option<SemanticHunk>=None;
    let mut old_cur=1u32;
    let mut new_cur=1u32;
    for line in raw_patch.lines(){
        if(line.starts_with("--- ")||line.starts_with("+++ ")||line.starts_with("\\ No newline")){continue;}
        if let Some((os,ns))=parse_hunk_header(line){
            if let Some(h)=cur.take(){if(!h.lines.is_empty()){hunks.push(h);}}
            old_cur=os.max(1);
            new_cur=ns.max(1);
            cur=Some(SemanticHunk{old_start_line:old_cur,new_start_line:new_cur,lines:Vec::new()});
            continue;
        }
        if let Some(ref mut h)=cur{
            if let Some(t)=line.strip_prefix('+'){
                h.lines.push(DiffLine{kind:DiffLineKind::Add,old_line:None,new_line:Some(new_cur),text:t.to_string()});
                new_cur+=1;
            }
            else if let Some(t)=line.strip_prefix('-'){
                h.lines.push(DiffLine{kind:DiffLineKind::Remove,old_line:Some(old_cur),new_line:None,text:t.to_string()});
                old_cur+=1;
            }
            else{
                let t=line.strip_prefix(' ').unwrap_or(line);
                h.lines.push(DiffLine{kind:DiffLineKind::Context,old_line:Some(old_cur),new_line:Some(new_cur),text:t.to_string()});
                old_cur+=1;
                new_cur+=1;
            }
        }
    }
    if let Some(h)=cur.take(){if(!h.lines.is_empty()){hunks.push(h);}}
    if(hunks.is_empty()&&!raw_patch.trim().is_empty()){
        let mut lines=Vec::new();
        for(i,line) in raw_patch.lines().enumerate(){
            let ln=i as u32+1;
            let(kind,text)=if let Some(t)=line.strip_prefix('+'){(DiffLineKind::Add,t.to_string())}
            else{
                (DiffLineKind::Context,line.to_string())
            };
            lines.push(DiffLine{kind,old_line:if(kind==DiffLineKind::Context){Some(ln)}else{None},new_line:Some(ln),text});
        }
        hunks.push(SemanticHunk{old_start_line:1,new_start_line:1,lines});
    }
    hunks
}
fn disambiguate_names(syms:&mut [ExtractedSymbol]){
    let mut seen:HashMap<String,u32>=HashMap::new();
    for s in syms.iter_mut(){
        if(s.qualified_name=="<top-level>"){continue;}
        let c=seen.entry(s.qualified_name.clone()).or_insert(0);
        *c+=1;
        if(*c>1){s.qualified_name=format!("{}#{}",s.qualified_name,*c);}
    }
}
fn make_card(path:&str,name:&str,kind:SymbolKind,ck:SymbolChangeKind,hunks:Vec<SemanticHunk>)->DiffCard{
    let layer=match kind{
        SymbolKind::RouteHandler=>ExecutionLayer::EntryPoint,
        SymbolKind::Config=>ExecutionLayer::ConfigOrInfra,
        _=>ExecutionLayer::BusinessLogic,
    };
    DiffCard{
        card_id:format!("{path}::{name}::{ck:?}"),
        order_index:0,
        layer,
        file_path:path.to_string(),
        symbol_name:name.to_string(),
        symbol_kind:kind,
        change_kind:ck,
        hunks,
        collapsed_noise_lines:0,
        callers:Vec::new(),
        callees:Vec::new(),
        checkpoints:Vec::new(),
    }
}
pub fn diff_ast_file(f:&PrFileInput,lang:SupportedLang)->Result<FileDiffOutcome,String>{
    let base_src=f.base_content.as_deref().unwrap_or("");
    let head_src=f.head_content.as_deref().unwrap_or("");
    let mut base_syms=if(!base_src.is_empty()){
        let bt=parse_source(lang,base_src)?;
        if(has_fatal_parse_error(&bt)){return Err(format!("Fatal parse error in base {}",f.path));}
        extract_symbols(&bt,base_src,lang)
    }
    else{
        Vec::new()
    };
    let mut head_syms=if(!head_src.is_empty()){
        let ht=parse_source(lang,head_src)?;
        if(has_fatal_parse_error(&ht)){return Err(format!("Fatal parse error in head {}",f.path));}
        extract_symbols(&ht,head_src,lang)
    }
    else{
        Vec::new()
    };
    disambiguate_names(&mut base_syms);
    disambiguate_names(&mut head_syms);
    let mut used_b=HashSet::new();
    let mut used_h=HashSet::new();
    let mut cards=Vec::new();
    let mut card_symbols=HashMap::new();
    let mut sym_noise=0u32;
    let mut base_by_name:HashMap<String,usize>=HashMap::new();
    for(bi,bs) in base_syms.iter().enumerate(){if(bs.qualified_name!="<top-level>"){base_by_name.insert(bs.qualified_name.clone(),bi);}}
    for(hi,hs) in head_syms.iter().enumerate(){
        if(hs.qualified_name=="<top-level>"){continue;}
        if let Some(&bi)=base_by_name.get(&hs.qualified_name){
            used_b.insert(bi);
            used_h.insert(hi);
            let bs=&base_syms[bi];
            if(bs.normalized_hash==hs.normalized_hash){
                if(hs.is_top_level_exec&&bs.exec_order_index!=hs.exec_order_index){
                    let c=make_card(&f.path,&hs.qualified_name,hs.symbol_kind,SymbolChangeKind::ReorderedOnly,context_hunk(&hs.text,bs.start_line,hs.start_line));
                    card_symbols.insert(c.card_id.clone(),(Some(bs.text.clone()),Some(hs.text.clone()),lang));
                    cards.push(c);
                }
                else if(bs.text!=hs.text){sym_noise+=count_raw_changed_lines(&bs.text,&hs.text);}
            }
            else{
                let hunks=diff_symbol_lines(&bs.text,&hs.text,bs.start_line,hs.start_line);
                let c=make_card(&f.path,&hs.qualified_name,hs.symbol_kind,SymbolChangeKind::Modified,hunks);
                card_symbols.insert(c.card_id.clone(),(Some(bs.text.clone()),Some(hs.text.clone()),lang));
                cards.push(c);
            }
        }
    }
    for(hi,hs) in head_syms.iter().enumerate(){
        if(used_h.contains(&hi)||!hs.is_top_level_exec){continue;}
        if let Some((bi,bs))=base_syms.iter().enumerate().find(|(i,b)|!used_b.contains(i)&&b.is_top_level_exec&&b.normalized_hash==hs.normalized_hash){
            used_b.insert(bi);
            used_h.insert(hi);
            if(bs.exec_order_index!=hs.exec_order_index){
                let c=make_card(&f.path,&hs.qualified_name,hs.symbol_kind,SymbolChangeKind::ReorderedOnly,context_hunk(&hs.text,bs.start_line,hs.start_line));
                card_symbols.insert(c.card_id.clone(),(Some(bs.text.clone()),Some(hs.text.clone()),lang));
                cards.push(c);
            }
            else if(bs.text!=hs.text){sym_noise+=count_raw_changed_lines(&bs.text,&hs.text);}
        }
    }
    for(hi,hs) in head_syms.iter().enumerate(){
        if(used_h.contains(&hi)){continue;}
        if(hs.qualified_name=="<imports>"&&f.status==FileChangeStatus::Added){sym_noise+=hs.text.lines().count() as u32;continue;}
        let hunks=single_sided_hunk(&hs.text,hs.start_line,true);
        let c=make_card(&f.path,&hs.qualified_name,hs.symbol_kind,SymbolChangeKind::Added,hunks);
        card_symbols.insert(c.card_id.clone(),(None,Some(hs.text.clone()),lang));
        cards.push(c);
    }
    for(bi,bs) in base_syms.iter().enumerate(){
        if(used_b.contains(&bi)){continue;}
        if(bs.qualified_name=="<imports>"&&f.status==FileChangeStatus::Removed){sym_noise+=bs.text.lines().count() as u32;continue;}
        let hunks=single_sided_hunk(&bs.text,bs.start_line,false);
        let c=make_card(&f.path,&bs.qualified_name,bs.symbol_kind,SymbolChangeKind::Removed,hunks);
        card_symbols.insert(c.card_id.clone(),(Some(bs.text.clone()),None,lang));
        cards.push(c);
    }
    let mut id_counts:HashMap<String,u32>=HashMap::new();
    for c in cards.iter_mut(){
        let base_id=c.card_id.clone();
        let n=id_counts.entry(base_id.clone()).or_insert(0);
        *n+=1;
        if(*n>1){
            let new_id=format!("{}#{}",base_id,*n);
            if let Some(v)=card_symbols.remove(&base_id){card_symbols.insert(new_id.clone(),v);}
            c.card_id=new_id;
        }
    }
    if(cards.is_empty()){
        let raw_changed=if(base_src!=head_src){count_raw_changed_lines(base_src,head_src)}else{0};
        let noise_summary=if(raw_changed>0){
            Some(NoiseFileSummary{
                file_path:f.path.clone(),
                reason:"Formatting, comments, or import-only changes".into(),
                raw_changed_lines:raw_changed,
            })
        }
        else{
            None
        };
        return Ok(FileDiffOutcome{cards,card_symbols,noise_summary,collapsed_noise_lines:0});
    }
    cards[0].collapsed_noise_lines=sym_noise;
    Ok(FileDiffOutcome{cards,card_symbols,noise_summary:None,collapsed_noise_lines:sym_noise})
}
#[cfg(test)]
mod tests{
    use super::*;
    fn mk(path:&str,base:&str,head:&str)->PrFileInput{
        PrFileInput{
            path:path.into(),
            previous_path:None,
            status:FileChangeStatus::Modified,
            base_content:Some(base.into()),
            head_content:Some(head.into()),
            raw_patch:None,
        }
    }
    #[test]
    fn pure_formatting_collapses_into_noise_summary(){
        let f=mk("src/a.ts","// c\nexport function add(a:number,b:number){return a+b;}\n","export function add(\n  a: number,\n  b: number,\n) {\n  return a + b\n}\n");
        let o=diff_ast_file(&f,SupportedLang::TypeScript).unwrap();
        assert!(o.cards.is_empty());
        assert!(o.noise_summary.is_some());
    }
    #[test]
    fn single_edit_with_reformatted_neighbor_keeps_noise_on_first_card(){
        let b="export function clean(x:number){return x+1;}\nexport function target(x:number){return x+2;}\n";
        let h="export function clean(\n  x: number\n) {\n  return x + 1\n}\nexport function target(x:number){return x+99;}\n";
        let o=diff_ast_file(&mk("src/b.ts",b,h),SupportedLang::TypeScript).unwrap();
        assert_eq!(o.cards.len(),1);
        assert_eq!(o.cards[0].symbol_name,"target");
        assert!(o.cards[0].collapsed_noise_lines>0);
        assert!(o.noise_summary.is_none());
    }
    #[test]
    fn detects_reordered_top_level_statements(){
        let b="initA();\ninitB();\n";
        let h="initB();\ninitA();\n";
        let o=diff_ast_file(&mk("src/init.ts",b,h),SupportedLang::TypeScript).unwrap();
        assert_eq!(o.cards.len(),2);
        assert!(o.cards.iter().all(|c|c.change_kind==SymbolChangeKind::ReorderedOnly));
    }
    #[test]
    fn parses_unified_patches_and_headerless_fallback(){
        let p="--- a/x.sql\n+++ b/x.sql\n@@ -1 +1,2 @@\n SELECT 1;\n+SELECT 2;\n\\ No newline at end of file\n";
        let h=parse_unified_patch(p);
        assert_eq!(h.len(),1);
        assert_eq!(h[0].lines[0].kind,DiffLineKind::Context);
        assert_eq!(h[0].lines[1].kind,DiffLineKind::Add);
        assert_eq!(h[0].lines[1].new_line,Some(2));
        let fb=parse_unified_patch("+line1\nline2");
        assert_eq!(fb.len(),1);
        assert_eq!(fb[0].lines[0].new_line,Some(1));
        assert_eq!(fb[0].lines[1].new_line,Some(2));
    }
}
