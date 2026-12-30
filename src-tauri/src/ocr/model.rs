use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct OcrFieldDefinition {
    pub key: String, pub prompt: String, pub kind: String, pub multiple: bool,
    pub max_items: usize, pub separator: String, pub required: bool, pub fallback: String,
    pub anchors: Vec<String>, pub pattern: String, pub strip_prefixes: Vec<String>, pub format: String,
}
impl Default for OcrFieldDefinition { fn default()->Self {Self{key:String::new(),prompt:String::new(),kind:"text".into(),multiple:false,max_items:5,separator:"、".into(),required:true,fallback:String::new(),anchors:vec![],pattern:String::new(),strip_prefixes:vec![],format:String::new()}} }
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct OcrProfile {
    pub id:String, pub name:String, pub keywords:Vec<String>, pub pages:String, pub dpi:u32,
    pub regions:Vec<OcrRegion>, pub fields:Vec<OcrFieldDefinition>, pub filename_pattern:String, pub threshold:f64,
    #[serde(default)] pub extra_titles:Vec<String>,
    #[serde(default)] pub noise_markers:Vec<String>,
    #[serde(default)] pub extra_headers:Vec<String>,
}
impl Default for OcrProfile {fn default()->Self{Self{id:uuid::Uuid::new_v4().to_string(),name:"新配置".into(),keywords:vec![],pages:"1".into(),dpi:200,regions:vec![],fields:vec![],filename_pattern:"{原文件名}".into(),threshold:0.75,extra_titles:vec![],noise_markers:vec![],extra_headers:vec![]}}}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all="camelCase", deny_unknown_fields)]
pub struct OcrRegion {pub page:u32,pub x:f64,pub y:f64,pub width:f64,pub height:f64,#[serde(default)] pub field_key:Option<String>}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct OcrLine {
    pub text:String,pub page:u32,pub score:f64,pub r#box:Vec<Vec<f64>>,
    #[serde(default)] pub page_size:Option<[f64;2]>,
    #[serde(default,skip_serializing_if="std::ops::Not::not")] pub pdf_text:bool,
    #[serde(default,skip_serializing_if="std::ops::Not::not")] pub orientation_uncertain:bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OcrFieldResult {pub value:String,pub source:String,pub confidence:Option<f64>,pub evidence:Vec<usize>,pub review:bool}
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct OcrDecisionLog {
    pub field_key: String,
    pub final_value: String,
    pub final_source: String,
    pub review_required: bool,
    pub review_reason: Option<String>,
    #[serde(default)] pub local_attempted: Option<bool>,
    pub local_candidate: Option<String>,
    pub local_rule_matched: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct OcrFileDiagnostics {
    pub ocr_lines_count: usize,
    pub ocr_elapsed_ms: u64,
    pub decisions: Vec<OcrDecisionLog>,
    pub logs: Vec<String>,
    #[serde(default)] pub profile_match: Option<OcrProfileMatch>,
    #[serde(default)] pub timings: Option<OcrTimings>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all="camelCase", default)]
pub struct OcrEngineTimings {
    pub model_load_ms:u64, pub render_ms:u64, pub inference_ms:u64,
    pub detect_ms:u64, pub classify_ms:u64, pub recognize_ms:u64,
    pub worker_cpu_ms:u64, pub pages_processed:u64, pub requests:u64,
    pub text_pages:u64, pub rotated_pages:u64, pub fast_pages:u64, pub orientation_retries:u64,
}
impl OcrEngineTimings {
    pub fn add(&mut self, other:Self){
        self.model_load_ms+=other.model_load_ms;self.render_ms+=other.render_ms;
        self.inference_ms+=other.inference_ms;self.detect_ms+=other.detect_ms;
        self.classify_ms+=other.classify_ms;self.recognize_ms+=other.recognize_ms;
        self.worker_cpu_ms+=other.worker_cpu_ms;self.pages_processed+=other.pages_processed;
        self.requests+=other.requests;
        self.text_pages+=other.text_pages;self.rotated_pages+=other.rotated_pages;
        self.fast_pages+=other.fast_pages;
        self.orientation_retries+=other.orientation_retries;
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all="camelCase", default)]
pub struct OcrTimings {
    // Pending clockwise PDF turns by page. Replaced on OCR retry and consumed on rename.
    #[serde(skip_serializing_if="BTreeMap::is_empty")] pub pdf_turns:BTreeMap<u32,u16>,
    pub engine:Option<OcrEngineTimings>, pub inference_threads:Option<u8>, pub reuse_recognition_memory:bool, pub worker_start_ms:u64, pub fingerprint_ms:u64,
    pub profile_match_ms:u64, pub extract_ms:u64, pub reused_pages:u32,
    pub region_fast_path:bool, pub region_fallback:bool,
    pub page_fallback:bool,
    pub classification_fast_path:bool, pub classification_fallback:bool,
    // The result cannot contain the duration of its own durable write. Live only.
    pub save_ms:Option<u64>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all="camelCase")]
pub struct OcrTaskProgress {
    pub id:String, pub status:String, pub workflow:OcrWorkflow,
    pub files:Vec<OcrFileResult>, pub complete_snapshot:bool, pub batch_elapsed_ms:Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrProfileMatch {
    pub outcome: String,
    pub message: String,
    pub page: u32,
    pub dpi: u32,
    pub lines_count: usize,
    pub candidates: Vec<OcrProfileCandidate>,
    #[serde(default)] pub probe_region:Option<OcrRegion>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrProfileCandidate {
    pub profile_id: String,
    pub profile_name: String,
    pub threshold: f64,
    pub score: usize,
    pub keywords: Vec<OcrKeywordMatch>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrKeywordMatch {
    pub keyword: String,
    pub normalized: String,
    pub hits: Vec<OcrKeywordHit>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrKeywordHit {
    pub line_index: usize,
    pub score: Option<f64>,
    pub accepted: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all="camelCase")]
pub struct OcrFileResult {
    pub id:String,pub path:String,pub original_name:String,pub status:String,pub error:String,
    pub profile:Option<OcrProfile>,pub lines:Vec<OcrLine>,pub fields:BTreeMap<String,OcrFieldResult>,
    pub proposed_name:String,pub reviewed:bool,pub elapsed_ms:u64,pub warning:String,
    #[serde(default)] pub fingerprint:String,
    #[serde(default)] pub diagnostics:Option<OcrFileDiagnostics>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all="camelCase")]
pub struct OcrTask {pub id:String,pub created:u64,pub status:String,#[serde(default)]pub concurrency:usize,#[serde(default)]pub batch_elapsed_ms:Option<u64>,pub profiles:Vec<OcrProfile>,pub files:Vec<OcrFileResult>,#[serde(default)]pub auto_match:bool,#[serde(default)]pub workflow:OcrWorkflow,#[serde(default)]pub cleared_file_ids:Vec<String>}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all="camelCase", default)]
pub struct OcrWorkflowOptions {pub export_format:String,pub export_directory:String,pub rename:String,pub rename_confirmed:bool}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all="camelCase", default)]
pub struct OcrWorkflow {pub enabled:bool,pub options:OcrWorkflowOptions,pub status:String,pub export_path:String,pub rename_batch_id:String,pub error:String,pub export_attempt:u32,pub export_sha256:String}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all="camelCase")]
pub struct OcrBootstrap {pub profiles:Vec<OcrProfile>,pub tasks:Vec<OcrTask>,pub batches:Vec<OcrRenameBatch>,pub engine_ready:bool,pub recommended_concurrency:usize,pub recommended_solo_threads:Option<u8>,pub unavailable_reason:Option<String>}
#[derive(Clone, Debug, Serialize)]
pub struct OcrImportResult {pub files:Vec<String>,pub errors:Vec<String>}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all="camelCase")]
pub struct OcrRenameItem {
    pub file_id:String,pub original:String,pub target:String,pub status:String,pub error:String,pub fingerprint:String,
    #[serde(default)]pub warning:String,
    #[serde(default,skip_serializing_if="Option::is_none")]pub pdf:Option<OcrPdfChange>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all="camelCase")]
pub struct OcrPdfChange {
    pub turns:BTreeMap<u32,u16>,
    // Only older batches have a permanent original to restore.
    #[serde(default,skip_serializing_if="String::is_empty")]pub backup:String,
    pub output_fingerprint:String,
    #[serde(default,skip_serializing_if="String::is_empty")]pub undo_fingerprint:String,
    #[serde(default,skip_serializing_if="String::is_empty")]pub swap_dir:String,
}
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct OcrRenameSummary {pub success:usize,pub failed:usize,pub pending:usize,pub blocked:usize}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all="camelCase")]
pub struct OcrRenameBatch {pub id:String,pub task_id:String,pub status:String,pub items:Vec<OcrRenameItem>,#[serde(default)]pub summary:OcrRenameSummary}
impl OcrRenameBatch {
    pub fn summarize(&mut self){
        let undo=self.status.starts_with("rollback");let mut summary=OcrRenameSummary::default();
        for item in &self.items {
            if (undo&&item.status=="undone")||(!undo&&item.status=="done"){summary.success+=1;}
            else if (!undo&&item.status=="failed")||(undo&&item.status=="done"&&!item.error.is_empty()){summary.failed+=1;}
            else if (!undo&&["pending","applying"].contains(&item.status.as_str()))||(undo&&["done","undoing"].contains(&item.status.as_str())){summary.pending+=1;}
            else{summary.blocked+=1;}
        }
        if undo{self.status=if summary.failed+summary.pending>0{if summary.success>0{"rollback_partial"}else{"rollback_failed"}}else{"rollback"}.into();}
        else if self.status!="preview"{self.status=if summary.failed+summary.pending+summary.blocked==0{"executed"}else if summary.success>0{"partial"}else{"failed"}.into();}
        self.summary=summary;
    }
}
pub fn now()->u64{std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs()}
#[cfg(test)]
mod rename_summary_tests {
    use super::*;
    #[test]
    fn old_partial_batches_and_failed_undo_never_report_full_success(){
        let mut batch:OcrRenameBatch=serde_json::from_value(serde_json::json!({"id":"old","taskId":"task","status":"executed","items":[
            {"fileId":"one","original":"one.pdf","target":"renamed.pdf","status":"done","error":"","fingerprint":"one"},
            {"fileId":"two","original":"two.pdf","target":"blocked.pdf","status":"failed","error":"目标被占用","fingerprint":"two"}
        ]})).unwrap();
        batch.summarize();assert_eq!(batch.status,"partial");assert_eq!((batch.summary.success,batch.summary.failed),(1,1));
        batch.status="rollback".into();batch.items[0].error="原名称被占用".into();batch.summarize();
        assert_eq!(batch.status,"rollback_failed");assert_eq!((batch.summary.success,batch.summary.failed),(0,1));
        batch.items[0].status="undone".into();batch.items[0].error.clear();batch.summarize();
        assert_eq!(batch.status,"rollback");assert_eq!((batch.summary.success,batch.summary.failed),(1,0));
    }
}
pub fn defaults()->Vec<OcrProfile>{
    let text=OcrProfile{id:"text".into(),name:"仅识别文字".into(),pages:"all".into(),..Default::default()};
    let field=|key:&str,prompt:&str,anchors:Vec<&str>,kind:&str|OcrFieldDefinition{key:key.into(),prompt:prompt.into(),kind:kind.into(),anchors:anchors.iter().map(|s|s.to_string()).collect(),strip_prefixes:anchors.iter().map(|s|s.to_string()).collect(),format:if kind=="date"{"%Y%m%d".into()}else{String::new()},..Default::default()};
    let quote=OcrProfile{id:"quote".into(),name:"报价单".into(),keywords:vec!["报价".into(),"Quotation".into(),"比价".into()],fields:vec![field("客户名称","选择采购方或买方，排除供应商和报价方",vec!["客户名称","客户","买方","需方"],"text"),OcrFieldDefinition{multiple:true,..field("产品名称","选择文档各分组明确列出的产品或物料名称，包含历史对比项；排除分组标题、条款、单位和金额",vec!["产品名称","品名","物料名称"],"text")},field("日期","选择报价日期或生效日期",vec!["报价日期","日期"],"date")],filename_pattern:"{客户名称}_{日期}_{产品名称}".into(),..Default::default()};
    let contract=OcrProfile{id:"contract".into(),name:"合同".into(),keywords:vec!["合同".into(),"协议".into()],pages:"1-2".into(),fields:vec![field("相对方","选择合同乙方或主要合作相对方",vec!["乙方","相对方"],"text"),field("合同类型","选择合同正式名称",vec!["合同名称","协议名称"],"text"),field("签约日期","选择签订或生效日期",vec!["签约日期","签订日期","生效日期"],"date")],filename_pattern:"{相对方}_{合同类型}_{签约日期}".into(),..Default::default()};
    vec![text,quote,contract]
}
