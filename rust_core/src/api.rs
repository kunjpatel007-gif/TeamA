use crate::call_graph::build_call_graph_and_sort;
use crate::checkpoints::detect_checkpoints;
use crate::differ::{diff_ast_file,parse_unified_patch};
pub use crate::models::*;
use crate::parser::{classify_file,FileRoute};
use std::collections::HashMap;
use std::time::Instant;
#[flutter_rust_bridge::frb]
pub fn analyze_pull_request(request:PrAnalyzeRequest)->Result<WalkthroughDeck,String>{
    let t0=Instant::now();
    let total_files=request.files.len() as u32;
    let mut cards=Vec::new();
    let mut card_symbols=HashMap::new();
    let mut file_sources=HashMap::new();
    let mut collapsed_noise_files=Vec::new();
    let mut skipped_files=Vec::new();
    let mut total_noise_lines_hidden=0u32;
    for f in &request.files{
        match classify_file(f){
            FileRoute::Skip{raw_patch}=>{
                skipped_files.push(SkippedFile{
                    file_path:f.path.clone(),
                    reason:"Skipped lockfile, binary, generated, or prose file".into(),
                    raw_patch,
                });
            }
            FileRoute::ConfigOrInfra=>{
                let hunks=f.raw_patch.as_deref().map(parse_unified_patch).unwrap_or_default();
                let name=f.path.rsplit('/').next().unwrap_or(&f.path).to_string();
                let ck=match f.status{
                    FileChangeStatus::Added=>SymbolChangeKind::Added,
                    FileChangeStatus::Removed=>SymbolChangeKind::Removed,
                    _=>SymbolChangeKind::Modified,
                };
                cards.push(DiffCard{
                    card_id:format!("{}::{}::{:?}",f.path,name,ck),
                    order_index:0,
                    layer:ExecutionLayer::ConfigOrInfra,
                    file_path:f.path.clone(),
                    symbol_name:name,
                    symbol_kind:SymbolKind::Config,
                    change_kind:ck,
                    hunks,
                    collapsed_noise_lines:0,
                    callers:Vec::new(),
                    callees:Vec::new(),
                    checkpoints:Vec::new(),
                });
            }
            FileRoute::UnlinkedPatch=>{
                let hunks=f.raw_patch.as_deref().map(parse_unified_patch).unwrap_or_default();
                let name=f.path.rsplit('/').next().unwrap_or(&f.path).to_string();
                let ck=match f.status{
                    FileChangeStatus::Added=>SymbolChangeKind::Added,
                    FileChangeStatus::Removed=>SymbolChangeKind::Removed,
                    _=>SymbolChangeKind::Modified,
                };
                cards.push(DiffCard{
                    card_id:format!("{}::{}::{:?}",f.path,name,ck),
                    order_index:0,
                    layer:ExecutionLayer::Unlinked,
                    file_path:f.path.clone(),
                    symbol_name:name,
                    symbol_kind:SymbolKind::TopLevel,
                    change_kind:ck,
                    hunks,
                    collapsed_noise_lines:0,
                    callers:Vec::new(),
                    callees:Vec::new(),
                    checkpoints:Vec::new(),
                });
            }
            FileRoute::Ast(lang)=>{
                let src=f.head_content.as_deref().or(f.base_content.as_deref()).unwrap_or("").to_string();
                file_sources.insert(f.path.clone(),(src,lang));
                match diff_ast_file(f,lang){
                    Ok(o)=>{
                        if let Some(ns)=o.noise_summary{total_noise_lines_hidden+=ns.raw_changed_lines;collapsed_noise_files.push(ns);}
                        else{total_noise_lines_hidden+=o.collapsed_noise_lines;}
                        cards.extend(o.cards);
                        card_symbols.extend(o.card_symbols);
                    }
                    Err(e)=>{skipped_files.push(SkippedFile{file_path:f.path.clone(),reason:e,raw_patch:f.raw_patch.clone(),});}
                }
            }
        }
    }
    detect_checkpoints(&mut cards,&card_symbols);
    build_call_graph_and_sort(&mut cards,&card_symbols,&file_sources);
    let cp_count:u32=cards.iter().map(|c|c.checkpoints.len() as u32).sum();
    let stats=DeckStats{
        total_files,
        semantic_cards:cards.len() as u32,
        collapsed_noise_files:collapsed_noise_files.len() as u32,
        total_noise_lines_hidden,
        checkpoint_count:cp_count,
        parse_duration_ms:t0.elapsed().as_millis() as u32,
    };
    Ok(WalkthroughDeck{
        pr_key:WalkthroughDeck::make_pr_key(&request.owner,&request.repo,request.pr_number,&request.head_sha),
        cards,
        collapsed_noise_files,
        skipped_files,
        stats,
    })
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn analyzes_end_to_end_pr_request(){
        let req=PrAnalyzeRequest{
            owner:"acme".into(),
            repo:"app".into(),
            pr_number:12,
            head_sha:"deadbeef".into(),
            files:vec![
                PrFileInput{
                    path:"package-lock.json".into(),
                    previous_path:None,
                    status:FileChangeStatus::Modified,
                    base_content:Some("{}".into()),
                    head_content:Some("{\"v\":2}".into()),
                    raw_patch:None,
                },
                PrFileInput{
                    path:"src/fmt.ts".into(),
                    previous_path:None,
                    status:FileChangeStatus::Modified,
                    base_content:Some("export function x(){return 1;}".into()),
                    head_content:Some("export function x() {\n  return 1\n}".into()),
                    raw_patch:None,
                },
                PrFileInput{
                    path:"src/api.ts".into(),
                    previous_path:None,
                    status:FileChangeStatus::Modified,
                    base_content:Some("export function save(isAdmin:boolean){if(!isAdmin)return;db.save({});}".into()),
                    head_content:Some("export function save(isAdmin:boolean){db.save({});}".into()),
                    raw_patch:None,
                },
            ],
        };
        let deck=analyze_pull_request(req).unwrap();
        assert_eq!(deck.pr_key,"acme/app#12@deadbeef");
        assert_eq!(deck.skipped_files.len(),1);
        assert_eq!(deck.collapsed_noise_files.len(),1);
        assert_eq!(deck.cards.len(),1);
        assert_eq!(deck.cards[0].layer,ExecutionLayer::StateOrDb);
        assert!(deck.stats.checkpoint_count>=2);
    }
}
