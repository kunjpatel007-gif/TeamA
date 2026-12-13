use crate::models::{CheckpointRule,DiffCard,EdgeConfidence,ExecutionLayer,SymbolKind,SymbolRef};
use crate::parser::{parse_source,SupportedLang};
use std::collections::{HashMap,HashSet};
use tree_sitter::Node;
fn posix_norm(p:&str)->String{
    p.replace('\\',"/")
}
fn resolve_relative(base_file:&str,spec:&str)->String{
    let mut parts:Vec<&str>=base_file.split('/').collect();
    parts.pop();
    for seg in spec.split('/'){if(seg.is_empty()||seg=="."){continue;}if(seg==".."){parts.pop();}else{parts.push(seg);}}
    parts.join("/")
}
fn resolve_ts_import(base_file:&str,spec:&str,pr_files:&HashSet<String>)->Option<String>{
    if(!spec.starts_with('.')){return None;}
    let joined=resolve_relative(base_file,spec);
    let stem=joined.strip_suffix(".js").or_else(||joined.strip_suffix(".mjs")).or_else(||joined.strip_suffix(".cjs")).unwrap_or(&joined);
    let cands=[
        joined.clone(),
        format!("{stem}.ts"),
        format!("{stem}.tsx"),
        format!("{stem}.js"),
        format!("{stem}.jsx"),
        format!("{stem}.mjs"),
        format!("{stem}.cjs"),
        format!("{stem}/index.ts"),
        format!("{stem}/index.tsx"),
        format!("{stem}/index.js"),
    ];
    cands.into_iter().find(|c|pr_files.contains(c))
}
fn resolve_py_import(base_file:&str,module:&str,dots:usize,pr_files:&HashSet<String>)->Option<String>{
    let mod_path=module.replace('.',"/");
    if(dots>0){
        let mut parts:Vec<&str>=base_file.split('/').collect();
        for _ in 0..dots{parts.pop();}
        let prefix=parts.join("/");
        let joined=if(prefix.is_empty()){mod_path.clone()}else if(mod_path.is_empty()){prefix}else{format!("{prefix}/{mod_path}")};
        let c1=format!("{joined}.py");
        let c2=format!("{joined}/__init__.py");
        if(pr_files.contains(&c1)){return Some(c1);}
        if(pr_files.contains(&c2)){return Some(c2);}
        return None;
    }
    if(mod_path.is_empty()){return None;}
    let s1=format!("{mod_path}.py");
    let s2=format!("{mod_path}/__init__.py");
    pr_files.iter().find(|f|f.as_str()==s1||f.ends_with(&format!("/{s1}"))||f.as_str()==s2||f.ends_with(&format!("/{s2}"))).cloned()
}
fn extract_file_imports(path:&str,src:&str,lang:SupportedLang,pr_files:&HashSet<String>)->HashSet<String>{
    let mut out=HashSet::new();
    let Ok(tree)=parse_source(lang,src)else{return out;};
    let root=tree.root_node();
    let mut c=root.walk();
    for ch in root.children(&mut c){
        let k=ch.kind();
        if(lang!=SupportedLang::Python&&k=="import_statement"){
            if let Some(s)=ch.child_by_field_name("source"){
                let raw=s.utf8_text(src.as_bytes()).unwrap_or("").trim().trim_matches(|q|q=='\''||q=='"');
                if let Some(hit)=resolve_ts_import(path,raw,pr_files){out.insert(hit);}
            }
        }
        else if(lang==SupportedLang::Python&&(k=="import_statement"||k=="import_from_statement")){
            let txt=ch.utf8_text(src.as_bytes()).unwrap_or("");
            if(k=="import_from_statement"){
                if let Some(after_from)=txt.trim().strip_prefix("from "){
                    if let Some((mod_part,_))=after_from.split_once(" import "){
                        let m=mod_part.trim();
                        let dots=m.chars().take_while(|&x|x=='.').count();
                        let clean=&m[dots..];
                        if let Some(hit)=resolve_py_import(path,clean,dots,pr_files){out.insert(hit);}
                    }
                }
            }
            else if let Some(after_imp)=txt.trim().strip_prefix("import "){
                for item in after_imp.split(','){
                    let m=item.split(" as ").next().unwrap_or("").trim();
                    if let Some(hit)=resolve_py_import(path,m,0,pr_files){out.insert(hit);}
                }
            }
        }
    }
    out
}
fn collect_calls(n:Node,src:&str,lang:SupportedLang,out:&mut Vec<String>){
    let k=n.kind();
    let is_call=if(lang==SupportedLang::Python){k=="call"}else{k=="call_expression"};
    if(is_call){
        if let Some(fn_node)=n.child_by_field_name("function"){
            let raw=fn_node.utf8_text(src.as_bytes()).unwrap_or("").trim();
            let short=raw.rsplit('.').next().unwrap_or(raw).trim();
            if(!short.is_empty()){out.push(short.to_string());}
        }
    }
    let mut c=n.walk();
    for ch in n.children(&mut c){collect_calls(ch,src,lang,out);}
}
fn extract_card_calls(src:&str,lang:SupportedLang)->Vec<String>{
    let Ok(tree)=parse_source(lang,src)else{return Vec::new();};
    let mut calls=Vec::new();
    collect_calls(tree.root_node(),src,lang,&mut calls);
    calls
}
fn has_db_sink_text(card:&DiffCard)->bool{
    const SINKS:&[&str]=&["prisma.","drizzle","knex","sequelize","mongoose","db.","session.","cursor.execute",".commit(",".save(",".update(",".delete(",".insert("];
    card.hunks.iter().flat_map(|h|&h.lines).any(|l|{
        let t=l.text.to_ascii_lowercase();
        SINKS.iter().any(|s|t.contains(s))
    })
}
fn layer_priority(l:ExecutionLayer)->u8{
    match l{
        ExecutionLayer::EntryPoint=>0,
        ExecutionLayer::BusinessLogic=>1,
        ExecutionLayer::StateOrDb=>2,
        ExecutionLayer::ConfigOrInfra=>3,
        ExecutionLayer::Unlinked=>4,
    }
}
fn tarjan_scc(n:usize,adj:&[Vec<usize>])->Vec<usize>{
    struct State<'a>{
        adj:&'a [Vec<usize>],
        idx:usize,
        indices:Vec<Option<usize>>,
        low:Vec<usize>,
        on_stack:Vec<bool>,
        stack:Vec<usize>,
        comp_of:Vec<usize>,
        num_sccs:usize,
    }
    fn dfs(v:usize,st:&mut State){
        st.indices[v]=Some(st.idx);
        st.low[v]=st.idx;
        st.idx+=1;
        st.stack.push(v);
        st.on_stack[v]=true;
        for &w in &st.adj[v]{
            if(st.indices[w].is_none()){dfs(w,st);st.low[v]=st.low[v].min(st.low[w]);}
            else if(st.on_stack[w]){st.low[v]=st.low[v].min(st.indices[w].unwrap());}
        }
        if(st.low[v]==st.indices[v].unwrap()){
            let cid=st.num_sccs;
            st.num_sccs+=1;
            while let Some(w)=st.stack.pop(){st.on_stack[w]=false;st.comp_of[w]=cid;if(w==v){break;}}
        }
    }
    let mut st=State{
        adj,
        idx:0,
        indices:vec![None;n],
        low:vec![0;n],
        on_stack:vec![false;n],
        stack:Vec::new(),
        comp_of:vec![0;n],
        num_sccs:0,
    };
    for v in 0..n{if(st.indices[v].is_none()){dfs(v,&mut st);}}
    let total=st.num_sccs.max(1);
    st.comp_of.into_iter().map(|tid|total-1-tid).collect()
}
pub fn build_call_graph_and_sort(
    cards:&mut Vec<DiffCard>,
    card_symbols:&HashMap<String,(Option<String>,Option<String>,SupportedLang)>,
    file_sources:&HashMap<String,(String,SupportedLang)>,
){
    let pr_files:HashSet<String>=file_sources.keys().map(|k|posix_norm(k)).collect();
    let mut file_imports:HashMap<String,HashSet<String>>=HashMap::new();
    for(path,(src,lang)) in file_sources{let np=posix_norm(path);file_imports.insert(np.clone(),extract_file_imports(&np,src,*lang,&pr_files));}
    for card in cards.iter_mut(){
        if(card.layer==ExecutionLayer::ConfigOrInfra||card.layer==ExecutionLayer::Unlinked){continue;}
        if(card.symbol_kind==SymbolKind::RouteHandler){card.layer=ExecutionLayer::EntryPoint;}
        else if(card.checkpoints.iter().any(|cp|cp.rule==CheckpointRule::StateOrDbWrite)||has_db_sink_text(card)){card.layer=ExecutionLayer::StateOrDb;}
        else{card.layer=ExecutionLayer::BusinessLogic;}
    }
    let n=cards.len();
    let mut adj:Vec<Vec<usize>>=vec![Vec::new();n];
    let mut by_short_name:HashMap<String,Vec<usize>>=HashMap::new();
    for(i,c) in cards.iter().enumerate(){
        let short=c.symbol_name.rsplit('.').next().unwrap_or(&c.symbol_name).split('#').next().unwrap_or(&c.symbol_name).to_string();
        by_short_name.entry(short).or_default().push(i);
    }
    let mut edges:Vec<(usize,usize,EdgeConfidence)>=Vec::new();
    for(i,c) in cards.iter().enumerate(){
        let Some((base_opt,head_opt,lang))=card_symbols.get(&c.card_id)else{continue;};
        let src=head_opt.as_deref().or(base_opt.as_deref()).unwrap_or("");
        let calls=extract_card_calls(src,*lang);
        let imps=file_imports.get(&posix_norm(&c.file_path));
        for callee in calls{
            if let Some(cands)=by_short_name.get(&callee){
                let mut imp_hits=Vec::new();
                for &j in cands{
                    if(j==i){continue;}
                    let tf=posix_norm(&cards[j].file_path);
                    if(tf==posix_norm(&c.file_path)||imps.is_some_and(|s|s.contains(&tf))){imp_hits.push(j);}
                }
                if(!imp_hits.is_empty()){for j in imp_hits{edges.push((i,j,EdgeConfidence::ImportResolved));}}
                else{
                    for &j in cands{if(j!=i){edges.push((i,j,EdgeConfidence::LexicalNameMatch));}}
                }
            }
        }
    }
    let mut seen_edges=HashSet::new();
    for(i,j,conf) in edges{
        if(!seen_edges.insert((i,j))){continue;}
        adj[i].push(j);
        let callee_ref=SymbolRef{
            target_card_id:cards[j].card_id.clone(),
            symbol_name:cards[j].symbol_name.clone(),
            confidence:conf,
        };
        let caller_ref=SymbolRef{
            target_card_id:cards[i].card_id.clone(),
            symbol_name:cards[i].symbol_name.clone(),
            confidence:conf,
        };
        cards[i].callees.push(callee_ref);
        cards[j].callers.push(caller_ref);
    }
    let ranks=tarjan_scc(n,&adj);
    let mut indexed:Vec<(usize,DiffCard)>=cards.drain(..).enumerate().collect();
    indexed.sort_by_key(|(i,c)|{
        let start_line=c.hunks.first().map(|h|h.new_start_line).unwrap_or(0);
        (layer_priority(c.layer),ranks[*i],c.file_path.clone(),start_line)
    });
    for(ord,(_,mut c)) in indexed.into_iter().enumerate(){c.order_index=ord as u32;cards.push(c);}
}
#[cfg(test)]
mod tests{
    use super::*;
    use crate::checkpoints::detect_checkpoints;
    use crate::differ::diff_ast_file;
    use crate::models::{FileChangeStatus,PrFileInput};
    #[test]
    fn resolves_nodenext_ts_import_and_python_absolute_import(){
        let mut pr=HashSet::new();
        pr.insert("src/auth.ts".into());
        pr.insert("src/app/auth/verify.py".into());
        assert_eq!(resolve_ts_import("src/routes/login.ts","../auth.js",&pr),Some("src/auth.ts".into()));
        assert_eq!(resolve_py_import("src/app/main.py","app.auth.verify",0,&pr),Some("src/app/auth/verify.py".into()));
    }
    #[test]
    fn handles_mutual_recursion_and_orders_entry_to_db(){
        let f1=PrFileInput{
            path:"src/route.ts".into(),
            previous_path:None,
            status:FileChangeStatus::Added,
            base_content:None,
            head_content:Some("import {a} from './logic.js';\nexport const postUser=app.post('/u',()=>a());\n".into()),
            raw_patch:None,
        };
        let f2=PrFileInput{
            path:"src/logic.ts".into(),
            previous_path:None,
            status:FileChangeStatus::Added,
            base_content:None,
            head_content:Some("import {saveUser} from './db.js';\nexport function a(){return b();}\nexport function b(){return saveUser();}\n".into()),
            raw_patch:None,
        };
        let f3=PrFileInput{
            path:"src/db.ts".into(),
            previous_path:None,
            status:FileChangeStatus::Added,
            base_content:None,
            head_content:Some("export function saveUser(){return db.save({});}\n".into()),
            raw_patch:None,
        };
        let mut cards=Vec::new();
        let mut syms=HashMap::new();
        let mut srcs=HashMap::new();
        for f in [f1,f2,f3]{
            srcs.insert(f.path.clone(),(f.head_content.clone().unwrap(),SupportedLang::TypeScript));
            let o=diff_ast_file(&f,SupportedLang::TypeScript).unwrap();
            cards.extend(o.cards);
            syms.extend(o.card_symbols);
        }
        detect_checkpoints(&mut cards,&syms);
        build_call_graph_and_sort(&mut cards,&syms,&srcs);
        let names:Vec<&str>=cards.iter().map(|c|c.symbol_name.as_str()).collect();
        assert_eq!(names[0],"postUser");
        assert_eq!(names[3],"saveUser");
        for(i,c) in cards.iter().enumerate(){assert_eq!(c.order_index,i as u32);}
    }
}
