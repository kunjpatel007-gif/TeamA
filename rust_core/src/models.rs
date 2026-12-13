use serde::{Deserialize,Serialize};
pub const MAX_FILE_BYTES:usize=512_000;
pub const MAX_PATCH_FALLBACK_BYTES:usize=100_000;
pub const LOCKFILES:&[&str]=&[
    "package-lock.json","pnpm-lock.yaml","yarn.lock","bun.lockb",
    "poetry.lock","uv.lock","Pipfile.lock","Cargo.lock",
];
pub const BINARY_EXTENSIONS:&[&str]=&[
    ".png",".jpg",".jpeg",".gif",".webp",".pdf",
    ".zip",".woff2",".ttf",".so",".dll",".exe",
];
#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
pub enum FileChangeStatus{Added,Modified,Removed,Renamed}
#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
pub enum ExecutionLayer{EntryPoint,BusinessLogic,StateOrDb,ConfigOrInfra,Unlinked}
#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
pub enum SymbolKind{Function,Method,Class,RouteHandler,TopLevel,Config}
#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
pub enum SymbolChangeKind{Added,Modified,Removed,ReorderedOnly}
#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
pub enum EdgeConfidence{ImportResolved,LexicalNameMatch}
#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
pub enum DiffLineKind{Context,Add,Remove}
#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
pub enum CheckpointRule{AuthBoundaryEdit,StateOrDbWrite,RemovedErrorHandling,DroppedAwait,EnvOrConfigMutation,}
#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
pub enum Severity{High,Medium}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct PrAnalyzeRequest{pub owner:String,pub repo:String,pub pr_number:u32,pub head_sha:String,pub files:Vec<PrFileInput>,}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct PrFileInput{
    pub path:String,
    pub previous_path:Option<String>,
    pub status:FileChangeStatus,
    pub base_content:Option<String>,
    pub head_content:Option<String>,
    pub raw_patch:Option<String>,
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct WalkthroughDeck{
    pub pr_key:String,
    pub cards:Vec<DiffCard>,
    pub collapsed_noise_files:Vec<NoiseFileSummary>,
    pub skipped_files:Vec<SkippedFile>,
    pub stats:DeckStats,
}
impl WalkthroughDeck{
    pub fn make_pr_key(owner:&str,repo:&str,pr_number:u32,head_sha:&str)->String{
        format!("{owner}/{repo}#{pr_number}@{head_sha}")
    }
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct DiffCard{
    pub card_id:String,
    pub order_index:u32,
    pub layer:ExecutionLayer,
    pub file_path:String,
    pub symbol_name:String,
    pub symbol_kind:SymbolKind,
    pub change_kind:SymbolChangeKind,
    pub hunks:Vec<SemanticHunk>,
    pub collapsed_noise_lines:u32,
    pub callers:Vec<SymbolRef>,
    pub callees:Vec<SymbolRef>,
    pub checkpoints:Vec<RiskCheckpoint>,
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct SemanticHunk{pub old_start_line:u32,pub new_start_line:u32,pub lines:Vec<DiffLine>,}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct DiffLine{pub kind:DiffLineKind,pub old_line:Option<u32>,pub new_line:Option<u32>,pub text:String,}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct RiskCheckpoint{
    pub id:String,
    pub rule:CheckpointRule,
    pub severity:Severity,
    pub line_number:u32,
    pub is_old_line:bool,
    pub title:String,
    pub evidence_snippet:String,
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct SymbolRef{pub target_card_id:String,pub symbol_name:String,pub confidence:EdgeConfidence,}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct NoiseFileSummary{pub file_path:String,pub reason:String,pub raw_changed_lines:u32,}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct SkippedFile{pub file_path:String,pub reason:String,pub raw_patch:Option<String>,}
#[derive(Debug,Clone,PartialEq,Eq,Default,Serialize,Deserialize)]
pub struct DeckStats{
    pub total_files:u32,
    pub semantic_cards:u32,
    pub collapsed_noise_files:u32,
    pub total_noise_lines_hidden:u32,
    pub checkpoint_count:u32,
    pub parse_duration_ms:u32,
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn builds_canonical_pr_key(){
        let k=WalkthroughDeck::make_pr_key("octocat","hello-world",42,"abc123def");
        assert_eq!(k,"octocat/hello-world#42@abc123def");
    }
    #[test]
    fn deserializes_pr_analyze_request_json(){
        let raw=r#"{"owner":"acme","repo":"api","pr_number":7,"head_sha":"deadbeef","files":[{"path":"src/auth.ts","previous_path":null,"status":"Modified","base_content":"export function login() {}","head_content":"export function login() { return true; }","raw_patch":null}]}"#;
        let req:PrAnalyzeRequest=serde_json::from_str(raw).expect("valid request json");
        assert_eq!(req.pr_number,7);
        assert_eq!(req.files.len(),1);
        assert_eq!(req.files[0].status,FileChangeStatus::Modified);
    }
    #[test]
    fn round_trips_walkthrough_deck_json(){
        let d=WalkthroughDeck{
            pr_key:WalkthroughDeck::make_pr_key("acme","api",7,"deadbeef"),
            cards:vec![DiffCard{
                card_id:"src/auth.ts::login::Modified".into(),
                order_index:0,
                layer:ExecutionLayer::EntryPoint,
                file_path:"src/auth.ts".into(),
                symbol_name:"login".into(),
                symbol_kind:SymbolKind::Function,
                change_kind:SymbolChangeKind::Modified,
                hunks:vec![SemanticHunk{
                    old_start_line:1,
                    new_start_line:1,
                    lines:vec![DiffLine{
                        kind:DiffLineKind::Remove,
                        old_line:Some(1),
                        new_line:None,
                        text:"if (!isAdmin) return;".into(),
                    }],
                }],
                collapsed_noise_lines:2,
                callers:vec![],
                callees:vec![],
                checkpoints:vec![RiskCheckpoint{
                    id:"cp1".into(),
                    rule:CheckpointRule::AuthBoundaryEdit,
                    severity:Severity::High,
                    line_number:1,
                    is_old_line:true,
                    title:"Auth guard removed".into(),
                    evidence_snippet:"if (!isAdmin) return;".into(),
                }],
            }],
            collapsed_noise_files:vec![],
            skipped_files:vec![SkippedFile{
                file_path:"README.md".into(),
                reason:"Readable prose doc".into(),
                raw_patch:Some("@@ -1 +1 @@\n-old\n+new".into()),
            }],
            stats:DeckStats::default(),
        };
        let j=serde_json::to_string(&d).expect("serialize deck");
        let p:WalkthroughDeck=serde_json::from_str(&j).expect("deserialize deck");
        assert_eq!(p,d);
        assert!(p.cards[0].checkpoints[0].is_old_line);
        assert!(p.skipped_files[0].raw_patch.is_some());
    }
}
