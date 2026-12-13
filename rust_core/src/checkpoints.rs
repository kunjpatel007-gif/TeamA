use crate::models::{CheckpointRule,DiffCard,DiffLineKind,ExecutionLayer,RiskCheckpoint,Severity};
use crate::parser::{parse_source,SupportedLang};
use std::collections::{HashMap,HashSet};
use tree_sitter::Node;
pub fn tokenize_identifier_words(s:&str)->Vec<String>{
    let mut out=Vec::new();
    let mut cur=String::new();
    let chars:Vec<char>=s.chars().collect();
    for(i,&ch) in chars.iter().enumerate(){
        if(!ch.is_ascii_alphanumeric()){if(!cur.is_empty()){out.push(cur.to_ascii_lowercase());cur.clear();}continue;}
        let prev_lower=i>0&&chars[i-1].is_ascii_lowercase();
        if(ch.is_ascii_uppercase()&&prev_lower&&!cur.is_empty()){out.push(cur.to_ascii_lowercase());cur.clear();}
        cur.push(ch);
    }
    if(!cur.is_empty()){out.push(cur.to_ascii_lowercase());}
    out
}
fn has_auth_keyword(line:&str)->bool{
    const KWS:&[&str]=&["auth","user","role","admin","perm","permission","token","session","acl","scope"];
    tokenize_identifier_words(line).iter().any(|w|KWS.contains(&w.as_str()))
}
fn has_state_sink(line:&str)->bool{
    let l=line.to_ascii_lowercase();
    const SINKS:&[&str]=&[
        "prisma.","drizzle","knex","sequelize","mongoose","db.","session.",
        "cursor.execute",".commit(",".save(",".update(",".delete(",".insert(",
    ];
    if(SINKS.iter().any(|s|l.contains(s))){return true;}
    if(l.contains("insert into ")||l.contains("update ")&&l.contains(" set ")||l.contains("delete from ")){return true;}
    let is_http=l.contains("fetch(")||l.contains("axios.");
    let is_mut=l.contains("post")||l.contains("put")||l.contains("patch")||l.contains("delete");
    is_http&&is_mut
}
fn has_env_sink(line:&str)->bool{
    line.contains("process.env")||line.contains("import.meta.env")||line.contains("os.environ")||line.contains("os.getenv")
}
fn count_ast_kinds(n:Node,kinds:&[&str])->usize{
    let mut cnt=if(kinds.contains(&n.kind())){1}else{0};
    let mut c=n.walk();
    for ch in n.children(&mut c){cnt+=count_ast_kinds(ch,kinds);}
    cnt
}
fn has_empty_catch_or_except(n:Node,src:&str,lang:SupportedLang)->bool{
    let k=n.kind();
    if(lang!=SupportedLang::Python&&k=="catch_clause"){
        if let Some(body)=n.child_by_field_name("body"){if(body.named_child_count()==0){return true;}}
    }
    if(lang==SupportedLang::Python&&k=="except_clause"){
        let t=n.utf8_text(src.as_bytes()).unwrap_or("");
        if(t.lines().any(|l|l.trim()=="pass")){return true;}
    }
    let mut c=n.walk();
    for ch in n.children(&mut c){if(has_empty_catch_or_except(ch,src,lang)){return true;}}
    false
}
fn mk_cp(card_id:&str,rule:CheckpointRule,sev:Severity,line:u32,is_old:bool,title:&str,snippet:&str)->RiskCheckpoint{
    RiskCheckpoint{
        id:format!("{card_id}::{rule:?}::{is_old}::{line}"),
        rule,
        severity:sev,
        line_number:line,
        is_old_line:is_old,
        title:title.to_string(),
        evidence_snippet:snippet.trim().chars().take(120).collect(),
    }
}
fn first_line_info(card:&DiffCard,want_old:bool)->(u32,String){
    for h in &card.hunks{
        for l in &h.lines{
            if(want_old&&l.kind==DiffLineKind::Remove){return (l.old_line.unwrap_or(h.old_start_line),l.text.clone());}
            if(!want_old&&l.kind==DiffLineKind::Add){return (l.new_line.unwrap_or(h.new_start_line),l.text.clone());}
        }
    }
    let fb=card.hunks.first().map(|h|if(want_old){h.old_start_line}else{h.new_start_line}).unwrap_or(1);
    (fb,card.symbol_name.clone())
}
pub fn detect_checkpoints(cards:&mut [DiffCard],card_symbols:&HashMap<String,(Option<String>,Option<String>,SupportedLang)>){
    for card in cards.iter_mut(){
        let mut cps=Vec::new();
        if(card.layer==ExecutionLayer::ConfigOrInfra){
            for h in &card.hunks{
                for l in &h.lines{
                    if(l.kind==DiffLineKind::Add||l.kind==DiffLineKind::Remove){
                        let is_old=l.kind==DiffLineKind::Remove;
                        let ln=if(is_old){l.old_line.unwrap_or(1)}else{l.new_line.unwrap_or(1)};
                        cps.push(mk_cp(&card.card_id,CheckpointRule::EnvOrConfigMutation,Severity::Medium,ln,is_old,"Config or environment file modified",&l.text));
                        break;
                    }
                }
                if(!cps.is_empty()){break;}
            }
            card.checkpoints=cps;
            continue;
        }
        let mut has_auth_or_err=false;
        for h in &card.hunks{
            for l in &h.lines{
                if((l.kind==DiffLineKind::Add||l.kind==DiffLineKind::Remove)&&has_auth_keyword(&l.text)){
                    let is_old=l.kind==DiffLineKind::Remove;
                    let ln=if(is_old){l.old_line.unwrap_or(1)}else{l.new_line.unwrap_or(1)};
                    cps.push(mk_cp(&card.card_id,CheckpointRule::AuthBoundaryEdit,Severity::High,ln,is_old,"Auth or permission logic modified",&l.text));
                    has_auth_or_err=true;
                    break;
                }
            }
            if(has_auth_or_err){break;}
        }
        if let Some((base_opt,head_opt,lang))=card_symbols.get(&card.card_id){
            let base_src=base_opt.as_deref().unwrap_or("");
            let head_src=head_opt.as_deref().unwrap_or("");
            let bt=if(!base_src.is_empty()){parse_source(*lang,base_src).ok()}else{None};
            let ht=if(!head_src.is_empty()){parse_source(*lang,head_src).ok()}else{None};
            let err_kinds:&[&str]=if(*lang==SupportedLang::Python){&["try_statement","except_clause"]}else{&["try_statement","catch_clause"]};
            let b_err=bt.as_ref().map(|t|count_ast_kinds(t.root_node(),err_kinds)).unwrap_or(0);
            let h_err=ht.as_ref().map(|t|count_ast_kinds(t.root_node(),err_kinds)).unwrap_or(0);
            if(b_err>h_err){
                let(ln,snip)=first_line_info(card,true);
                cps.push(mk_cp(&card.card_id,CheckpointRule::RemovedErrorHandling,Severity::High,ln,true,"Error handling removed",&snip));
                has_auth_or_err=true;
            }
            else if(ht.as_ref().is_some_and(|t|has_empty_catch_or_except(t.root_node(),head_src,*lang))&&!bt.as_ref().is_some_and(|t|has_empty_catch_or_except(t.root_node(),base_src,*lang))){
                let(ln,snip)=first_line_info(card,false);
                cps.push(mk_cp(&card.card_id,CheckpointRule::RemovedErrorHandling,Severity::High,ln,false,"Empty catch/except block added",&snip));
                has_auth_or_err=true;
            }
            let await_kind=if(*lang==SupportedLang::Python){&["await"][..]}else{&["await_expression"][..]};
            let call_kind=if(*lang==SupportedLang::Python){&["call"][..]}else{&["call_expression"][..]};
            let b_await=bt.as_ref().map(|t|count_ast_kinds(t.root_node(),await_kind)).unwrap_or(0);
            let h_await=ht.as_ref().map(|t|count_ast_kinds(t.root_node(),await_kind)).unwrap_or(0);
            let h_calls=ht.as_ref().map(|t|count_ast_kinds(t.root_node(),call_kind)).unwrap_or(0);
            if(b_await>h_await&&h_calls>0){
                let(ln,snip)=first_line_info(card,false);
                cps.push(mk_cp(&card.card_id,CheckpointRule::DroppedAwait,Severity::High,ln,false,"Await removed from async call",&snip));
            }
        }
        let mut added_sink:Option<(u32,String)>=None;
        let mut ctx_sink:Option<(u32,String)>=None;
        let mut added_env:Option<(u32,String)>=None;
        for h in &card.hunks{
            for l in &h.lines{
                if(l.kind==DiffLineKind::Add&&added_sink.is_none()&&has_state_sink(&l.text)){added_sink=Some((l.new_line.unwrap_or(1),l.text.clone()));}
                else if(l.kind==DiffLineKind::Context&&ctx_sink.is_none()&&has_state_sink(&l.text)){ctx_sink=Some((l.new_line.unwrap_or(1),l.text.clone()));}
                if(l.kind==DiffLineKind::Add&&added_env.is_none()&&has_env_sink(&l.text)){added_env=Some((l.new_line.unwrap_or(1),l.text.clone()));}
            }
        }
        if let Some((ln,snip))=added_sink{
            cps.push(mk_cp(&card.card_id,CheckpointRule::StateOrDbWrite,Severity::High,ln,false,"New state or database write",&snip));
        }
        else if(has_auth_or_err){
            if let Some((ln,snip))=ctx_sink{
                cps.push(mk_cp(&card.card_id,CheckpointRule::StateOrDbWrite,Severity::Medium,ln,false,"Unchanged state write near removed guard",&snip));
            }
        }
        if let Some((ln,snip))=added_env{
            cps.push(mk_cp(&card.card_id,CheckpointRule::EnvOrConfigMutation,Severity::Medium,ln,false,"Environment variable access added",&snip));
        }
        let mut seen=HashSet::new();
        cps.retain(|cp|seen.insert(cp.id.clone()));
        card.checkpoints=cps;
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    use crate::differ::diff_ast_file;
    use crate::models::{FileChangeStatus,PrFileInput,SemanticHunk,SymbolChangeKind,SymbolKind};
    fn run_one(path:&str,base:&str,head:&str,lang:SupportedLang)->Vec<DiffCard>{
        let f=PrFileInput{
            path:path.into(),
            previous_path:None,
            status:FileChangeStatus::Modified,
            base_content:Some(base.into()),
            head_content:Some(head.into()),
            raw_patch:None,
        };
        let mut o=diff_ast_file(&f,lang).unwrap();
        detect_checkpoints(&mut o.cards,&o.card_symbols);
        o.cards
    }
    #[test]
    fn avoids_false_positive_on_temperature(){
        let cards=run_one("src/weather.ts","export function read(x:number){return x;}","export function read(temperature:number){return temperature;}",SupportedLang::TypeScript);
        assert!(cards[0].checkpoints.iter().all(|c|c.rule!=CheckpointRule::AuthBoundaryEdit));
    }
    #[test]
    fn flags_removed_catch_with_is_old_line(){
        let b="export function run(){try{work();}catch(e){log(e);}}";
        let h="export function run(){work();}";
        let cards=run_one("src/run.ts",b,h,SupportedLang::TypeScript);
        let cp=cards[0].checkpoints.iter().find(|c|c.rule==CheckpointRule::RemovedErrorHandling).unwrap();
        assert_eq!(cp.severity,Severity::High);
        assert!(cp.is_old_line);
    }
    #[test]
    fn flags_two_tier_state_write_when_auth_removed(){
        let b="export function save(isAdmin:boolean,d:any){\n  if(!isAdmin) return;\n  db.save(d);\n}\n";
        let h="export function save(isAdmin:boolean,d:any){\n  db.save(d);\n}\n";
        let cards=run_one("src/save.ts",b,h,SupportedLang::TypeScript);
        assert!(cards[0].checkpoints.iter().any(|c|c.rule==CheckpointRule::AuthBoundaryEdit&&c.severity==Severity::High));
        assert!(cards[0].checkpoints.iter().any(|c|c.rule==CheckpointRule::StateOrDbWrite&&c.severity==Severity::Medium));
    }
    #[test]
    fn flags_python_dropped_await(){
        let b="async def sync():\n    await push()\n";
        let h="async def sync():\n    push()\n";
        let cards=run_one("app/sync.py",b,h,SupportedLang::Python);
        assert!(cards[0].checkpoints.iter().any(|c|c.rule==CheckpointRule::DroppedAwait));
    }
    #[test]
    fn flags_config_env_mutation(){
        let mut cards=vec![DiffCard{
            card_id:".env::config::Modified".into(),
            order_index:0,
            layer:ExecutionLayer::ConfigOrInfra,
            file_path:".env.example".into(),
            symbol_name:".env.example".into(),
            symbol_kind:SymbolKind::Config,
            change_kind:SymbolChangeKind::Modified,
            hunks:vec![SemanticHunk{
                old_start_line:1,
                new_start_line:1,
                lines:vec![crate::models::DiffLine{
                    kind:DiffLineKind::Add,
                    old_line:None,
                    new_line:Some(1),
                    text:"SECRET=abc".into(),
                }],
            }],
            collapsed_noise_lines:0,
            callers:vec![],
            callees:vec![],
            checkpoints:vec![],
        }];
        detect_checkpoints(&mut cards,&HashMap::new());
        assert_eq!(cards[0].checkpoints[0].rule,CheckpointRule::EnvOrConfigMutation);
    }
}
