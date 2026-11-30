use axum::{extract::{Multipart, Path, State}, http::StatusCode, response::Html, Json};
use calamine::{open_workbook_auto_from_rs, Reader};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use std::{collections::HashMap, io::Cursor};
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};
use uuid::Uuid;
use validator::Validate;
use crate::{error::AppError, state::AppState};

const LEVELS: [&str;12] = ["N1","PN1","N2","PN2","N3","PN3","N4","PN4","E1","E2","E3","E4"];
const APNEA_LEVELS: [&str;7] = ["Débutant","Apnéiste (Indoor Freediver 1*)","Apnéiste en eau libre (Outdoor Freediver 1*)","Apnéiste confirmé (Indoor Freediver 2*)","MEF1","MEF2","IE2"];
const MAX_MEMBER_IMPORT_BYTES: usize = 10 * 1024 * 1024;
const EQ_SELECT: &str = "SELECT e.id,e.qr_uuid,e.category_id,c.name category_name,e.name,e.brand,e.regulator_connection,e.size,e.description,e.serial_number,e.attributes,e.responsible_member_id,e.characteristic_date,e.status,e.condition_status,e.created_at,e.updated_at,l.member_id current_member_id,m.full_name current_member_name,l.checked_out_at current_checked_out_at,l.due_at,t.status_after_tiv tiv_status,t.post_tiv_status FROM equipment e LEFT JOIN equipment_categories c ON c.id=e.category_id LEFT JOIN loans l ON l.equipment_id=e.id AND l.returned_at IS NULL LEFT JOIN members m ON m.id=l.member_id LEFT JOIN latest_equipment_tiv t ON t.equipment_id=e.id";
const LOAN_SELECT: &str = "SELECT l.id,l.loan_group_id,l.equipment_id,e.name equipment_name,l.member_id,m.full_name member_name,l.checked_out_at,l.due_at,l.returned_at,l.notes FROM loans l JOIN equipment e ON e.id=l.equipment_id JOIN members m ON m.id=l.member_id";
const TIV_SELECT: &str = "SELECT i.id,i.equipment_id,i.inspection_date,r.val_mp_bar,r.gauge_pressure_indication,r.second_stage_hose_first_stage,r.second_stage_hose_second_stage,r.ds_hose_first_stage,r.ds_hose_ds,r.octopus_hose_first_stage,r.octopus_hose_octopus,r.gauge_hose_first_stage,r.gauge_hose_gauge,c.ffessm_database_ok,c.tiv_technician,c.post_tiv_status,c.external_repairs,c.internal_repairs,s.octo_hook,s.functional_dumps,s.fen_stop_functional,s.marking_ok,s.general_condition,s.holds_pressure_30min,i.comments,i.status_after_tiv,i.entry_type,i.created_at FROM equipment_tiv_inspections i LEFT JOIN equipment_tiv_regulator_details r ON r.inspection_id=i.id LEFT JOIN equipment_tiv_cylinder_details c ON c.inspection_id=i.id LEFT JOIN equipment_tiv_stab_details s ON s.inspection_id=i.id";

#[derive(Debug,Serialize,FromRow)] pub struct Equipment { pub id:Uuid,pub qr_uuid:Uuid,pub category_id:Option<Uuid>,pub category_name:Option<String>,pub name:String,pub brand:Option<String>,pub regulator_connection:Option<String>,pub size:Option<String>,pub description:Option<String>,pub serial_number:Option<String>,pub attributes:serde_json::Value,pub responsible_member_id:Option<Uuid>,pub characteristic_date:Option<chrono::NaiveDate>,pub status:String,pub condition_status:String,pub created_at:DateTime<Utc>,pub updated_at:DateTime<Utc>,pub current_member_id:Option<Uuid>,pub current_member_name:Option<String>,pub current_checked_out_at:Option<DateTime<Utc>>,pub due_at:Option<NaiveDate>,pub tiv_status:Option<String>,pub post_tiv_status:Option<String> }
#[derive(Debug,Serialize,FromRow)] pub struct Member { pub id:Uuid,pub full_name:String,pub diving_level:Option<String>,pub apnea_level:Option<String>,pub active:bool,pub material:bool,pub tiv_qualified:bool,pub created_at:DateTime<Utc> }
#[derive(Debug,Serialize,FromRow)] pub struct Loan { pub id:Uuid,pub loan_group_id:Uuid,pub equipment_id:Uuid,pub equipment_name:String,pub member_id:Uuid,pub member_name:String,pub checked_out_at:DateTime<Utc>,pub due_at:Option<NaiveDate>,pub returned_at:Option<DateTime<Utc>>,pub notes:Option<String> }
#[derive(Debug,Serialize,FromRow)] pub struct EquipmentEvent { pub id:Uuid,pub equipment_id:Uuid,pub loan_id:Option<Uuid>,pub event_type:String,pub from_state:Option<serde_json::Value>,pub to_state:Option<serde_json::Value>,pub comment:String,pub occurred_at:DateTime<Utc> }
#[derive(Debug,Serialize,FromRow)] pub struct Category { pub id:Uuid,pub name:String,pub description:Option<String> }
#[derive(Debug,Deserialize,Validate)] pub struct NewEquipment { #[validate(length(min=1,max=160))] pub name:String,pub category_id:Option<Uuid>,#[validate(length(max=120))] pub brand:Option<String>,pub regulator_connection:Option<String>,#[validate(length(max=40))] pub size:Option<String>,pub description:Option<String>,pub serial_number:Option<String>,#[serde(default)] pub attributes:serde_json::Value,pub responsible_member_id:Option<Uuid>,pub characteristic_date:Option<chrono::NaiveDate>,pub comment:Option<String> }
#[derive(Debug, Deserialize, Validate)]
pub struct UpdateEquipment {
    #[validate(length(min = 1, max = 160))]
    pub name: String,
    pub category_id: Option<Uuid>,
    #[validate(length(max = 120))]
    pub brand: Option<String>,
    pub regulator_connection: Option<String>,
    #[validate(length(max = 40))]
    pub size: Option<String>,
    pub description: Option<String>,
    pub serial_number: Option<String>,
    #[serde(default)] pub attributes: serde_json::Value,
    pub responsible_member_id: Option<Uuid>,
    pub characteristic_date: Option<chrono::NaiveDate>,
    pub comment: Option<String>,
}
#[derive(Debug,Deserialize)] pub struct NewCategory { pub name:String,pub description:Option<String> }
#[derive(Debug,Deserialize,Validate)] pub struct NewMember { #[validate(length(min=1,max=160))] pub full_name:String,pub diving_level:String,#[serde(default)] pub apnea_level:Option<String>,#[serde(default)] pub material:bool,#[serde(default)] pub tiv_qualified:bool }
#[derive(Debug, Deserialize, Default)]
pub struct UpdateMember {
    pub full_name: Option<String>,
    pub diving_level: Option<String>,
    pub apnea_level: Option<String>,
    pub active: Option<bool>,
    pub material: Option<bool>,
    pub tiv_qualified: Option<bool>,
}
#[derive(Debug,Serialize,FromRow)]
pub struct TivInspection {
    pub id: Uuid,
    pub equipment_id: Uuid,
    pub inspection_date: chrono::NaiveDate,
    pub val_mp_bar: Option<f64>,
    pub gauge_pressure_indication: Option<f64>,
    pub second_stage_hose_first_stage: Option<String>,
    pub second_stage_hose_second_stage: Option<String>,
    pub ds_hose_first_stage: Option<String>,
    pub ds_hose_ds: Option<String>,
    pub octopus_hose_first_stage: Option<String>,
    pub octopus_hose_octopus: Option<String>,
    pub gauge_hose_first_stage: Option<String>,
    pub gauge_hose_gauge: Option<String>,
    pub ffessm_database_ok: Option<bool>,
    pub tiv_technician: Option<String>,
    pub post_tiv_status: Option<String>,
    pub external_repairs: Option<String>,
    pub internal_repairs: Option<String>,
    pub octo_hook: Option<bool>,
    pub functional_dumps: Option<bool>,
    pub fen_stop_functional: Option<bool>,
    pub marking_ok: Option<bool>,
    pub general_condition: Option<String>,
    pub holds_pressure_30min: Option<bool>,
    pub comments: Option<String>,
    pub status_after_tiv: String,
    pub entry_type: String,
    pub created_at: DateTime<Utc>,
}
#[derive(Debug,Deserialize)]
pub struct NewTivInspection {
    pub inspection_date: chrono::NaiveDate,
    pub val_mp_bar: Option<f64>,
    pub gauge_pressure_indication: Option<f64>,
    pub second_stage_hose_first_stage: Option<String>,
    pub second_stage_hose_second_stage: Option<String>,
    pub ds_hose_first_stage: Option<String>,
    pub ds_hose_ds: Option<String>,
    pub octopus_hose_first_stage: Option<String>,
    pub octopus_hose_octopus: Option<String>,
    pub gauge_hose_first_stage: Option<String>,
    pub gauge_hose_gauge: Option<String>,
    pub ffessm_database_ok: Option<bool>,
    pub tiv_technician: Option<String>,
    pub post_tiv_status: Option<String>,
    pub external_repairs: Option<String>,
    pub internal_repairs: Option<String>,
    pub octo_hook: Option<bool>,
    pub functional_dumps: Option<bool>,
    pub fen_stop_functional: Option<bool>,
    pub marking_ok: Option<bool>,
    pub general_condition: Option<String>,
    pub holds_pressure_30min: Option<bool>,
    pub comments: Option<String>,
    pub status_after_tiv: String,
}
#[derive(Debug,Deserialize)] pub struct CheckoutRequest { pub equipment_id:Option<Uuid>,pub equipment_ids:Option<Vec<Uuid>>,pub member_id:Uuid,pub due_at:Option<NaiveDate>,pub notes:Option<String>,pub comment:Option<String> }
#[derive(Debug,Deserialize,Default)] pub struct ReturnRequest { pub comment:Option<String>,pub condition_status:Option<String> }
#[derive(Debug,Deserialize)] pub struct ÉtatRequest { pub condition_status:String,pub comment:String }
#[derive(Debug,Deserialize)] pub struct RevisionRequest { pub comment:String }
fn check_comment(c:&str)->Result<(),AppError>{if c.trim().is_empty(){return Err(AppError::BadRequest("A non-empty comment is required".into()))}if c.len()>2000{return Err(AppError::BadRequest("Comment must be at most 2000 characters".into()))}Ok(())}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum EquipmentClass { Regulator, Stab, Cylinder, Other }

fn equipment_class(category_name:Option<&str>)->EquipmentClass {
    let name=category_name.unwrap_or_default().to_lowercase();
    if name.contains("détendeur")||name.contains("detendeur")||name.contains("regulator") {
        EquipmentClass::Regulator
    } else if name.contains("stab")||name.contains("buoyancy") {
        EquipmentClass::Stab
    } else if name.contains("bouteille")||name.contains("cylinder") {
        EquipmentClass::Cylinder
    } else {
        EquipmentClass::Other
    }
}

pub async fn health()->Json<serde_json::Value>{Json(serde_json::json!({"status":"ok"}))}
pub async fn dashboard(State(s):State<AppState>)->Result<Html<String>,AppError>{
 let members:i64=sqlx::query_scalar("SELECT count(*) FROM members WHERE active=true").fetch_one(&s.db).await?;
 let eq:i64=sqlx::query_scalar("SELECT count(*) FROM equipment").fetch_one(&s.db).await?;
 let ready:i64=sqlx::query_scalar("SELECT count(*) FROM equipment e LEFT JOIN latest_equipment_tiv t ON t.equipment_id=e.id WHERE e.status='available' AND e.condition_status='ready' AND (t.status_after_tiv IS NULL OR t.status_after_tiv='OK') AND (t.post_tiv_status IS NULL OR t.post_tiv_status='OK')").fetch_one(&s.db).await?;
 let repair:i64=sqlx::query_scalar("SELECT count(*) FROM equipment WHERE condition_status='needs_repair'").fetch_one(&s.db).await?;
 let loans:i64=sqlx::query_scalar("SELECT count(*) FROM loans WHERE returned_at IS NULL").fetch_one(&s.db).await?;
 let class_rows=sqlx::query_as::<_,(Option<String>,i64,i64,i64,i64,i64)>("SELECT c.name,COUNT(e.id),COUNT(e.id) FILTER (WHERE e.status='available' AND e.condition_status='ready' AND (t.status_after_tiv IS NULL OR t.status_after_tiv='OK') AND (t.post_tiv_status IS NULL OR t.post_tiv_status='OK')),COUNT(e.id) FILTER (WHERE e.status IN ('checked_out','in_revision')),COUNT(e.id) FILTER (WHERE e.condition_status='needs_repair'),COUNT(e.id) FILTER (WHERE (t.status_after_tiv='À réviser' OR t.post_tiv_status='À requalifier') AND e.status<>'in_revision') FROM equipment e LEFT JOIN equipment_categories c ON c.id=e.category_id LEFT JOIN latest_equipment_tiv t ON t.equipment_id=e.id GROUP BY c.name").fetch_all(&s.db).await?;
 let (mut regulators,mut stabs,mut cylinders,mut other_equipment)=((0i64,0i64,0i64,0i64,0i64),(0i64,0i64,0i64,0i64,0i64),(0i64,0i64,0i64,0i64,0i64),(0i64,0i64,0i64,0i64,0i64));
 for (name,total,in_stock,on_loan_revision,needs_repair,awaiting_review) in class_rows {
  let totals=match equipment_class(name.as_deref()) {
   EquipmentClass::Regulator=>&mut regulators,
   EquipmentClass::Stab=>&mut stabs,
   EquipmentClass::Cylinder=>&mut cylinders,
   EquipmentClass::Other=>&mut other_equipment,
  };
  totals.0+=total;totals.1+=in_stock;totals.2+=on_loan_revision;totals.3+=needs_repair;totals.4+=awaiting_review;
 }
 let category_stats=[
  ("Détendeurs",regulators),("Stabs",stabs),("Bouteilles",cylinders),("Others",other_equipment)
 ].iter().map(|(name,(total,in_stock,on_loan_revision,needs_repair,awaiting_review))|format!("<tr><th>{name}</th><td>{total}</td><td>{in_stock}</td><td>{on_loan_revision}</td><td>{needs_repair}</td><td>{awaiting_review}</td></tr>")).collect::<String>();
 let levels=LEVELS.iter().map(|x|format!("<option value=\"{x}\">{x}</option>")).collect::<String>();
 let apnea_levels=APNEA_LEVELS.iter().map(|x|format!("<option value=\"{x}\">{x}</option>")).collect::<String>();
let html=r###"<!doctype html><html lang="fr"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Gestion du club de plongée</title><style>
:root{--bg:#071923;--p:#102936;--line:#254655;--txt:#edf7fa;--muted:#91abb7;--mint:#64e0c0;--warn:#ffc66d;--red:#ff8989}*{box-sizing:border-box}body{margin:0;background:radial-gradient(ellipse at 85% -10%,#174052 0,transparent 38%),var(--bg);color:var(--txt);font:14px/1.5 system-ui,sans-serif}.shell{max-width:1400px;margin:auto;padding:28px 22px 55px}.top,.head,.tools,.actions{display:flex;justify-content:space-between;align-items:center;gap:12px;flex-wrap:wrap}.top{margin-bottom:24px}.eyebrow{color:var(--mint);font-size:11px;letter-spacing:.15em;font-weight:800}h1{margin:3px 0;font-size:32px}h2{font-size:18px;margin:0}.muted{color:var(--muted)}.stats{display:grid;grid-template-columns:repeat(5,1fr);gap:12px;margin-bottom:18px}.class-stats{grid-template-columns:repeat(4,1fr);margin-top:-6px}.class-stats .stat strong{font-size:24px}.stat,.panel{background:linear-gradient(145deg,#153443,#0d232f);border:1px solid var(--line);border-radius:15px;padding:17px;box-shadow:0 10px 30px #0002}.stat strong{display:block;font-size:29px}.stat small{color:var(--muted)}.tabs{display:flex;gap:8px;margin-bottom:15px;flex-wrap:wrap}.tab,button{border:0;border-radius:9px;padding:10px 14px;background:var(--mint);color:#06232b;font-weight:800;cursor:pointer}.tab{background:#102936;color:#c5d8df;border:1px solid var(--line)}.tab.active{background:var(--mint);color:#06232b}.view{display:none}.view.active{display:block}.layout{display:grid;grid-template-columns:minmax(0,1.5fr) minmax(280px,.8fr);gap:15px;align-items:start}.panel{margin-bottom:15px}.head{margin-bottom:14px}input,select,textarea{width:100%;min-width:0;background:#091f2a;color:var(--txt);border:1px solid var(--line);border-radius:8px;padding:10px;font:inherit}label{display:grid;gap:5px;color:#c4d7de;font-size:12px;flex:1;min-width:125px}[hidden]{display:none!important}.form{display:grid;gap:10px}.form-section{border:1px solid var(--line);border-radius:10px;padding:12px}.form-section h3{margin:0 0 9px;font-size:14px;color:var(--mint)}.formrow{display:flex;gap:8px;align-items:end;flex-wrap:wrap}.tablewrap{overflow:auto}table{width:100%;border-collapse:collapse;white-space:nowrap}th{text-align:left;color:var(--muted);font-size:10px;text-transform:uppercase;letter-spacing:.1em;padding:10px;border-bottom:1px solid var(--line)}td{padding:11px 9px;border-bottom:1px solid #24425088}.badge{display:inline-block;border-radius:7px;padding:3px 7px;font-size:11px;font-weight:800;background:#1b3b49}.good{background:#16483e;color:#8ef0d3}.bad{background:#55343a;color:#ffb0b0}.warn{background:#55472e;color:#ffdc9c}.secondary{background:#1b3b49;color:#d8e8ed;border:1px solid var(--line)}.notice{color:var(--mint);font-size:12px;min-height:18px}.empty{text-align:center;color:var(--muted);padding:25px}.checks{display:grid;grid-template-columns:repeat(2,1fr);gap:7px;max-height:200px;overflow:auto}.check{display:flex;gap:7px;align-items:center;background:#091f2a;padding:8px;border-radius:8px}.check input{width:auto}.modal{display:none;position:fixed;inset:0;background:#000b;place-items:center;padding:16px}.modal.open{display:grid}.modalbox{background:#102936;border:1px solid var(--line);border-radius:15px;padding:20px;width:min(900px,100%);max-height:90vh;overflow:auto}.event{border-left:2px solid #4b9d8d;padding:0 0 13px 12px;margin-left:6px}.event strong{display:block}.small{font-size:11px}@media(max-width:900px){.layout{grid-template-columns:1fr}.stats{grid-template-columns:repeat(3,1fr)}.class-stats{grid-template-columns:repeat(2,1fr)}}@media(max-width:600px){.shell{padding:18px 12px}.stats{grid-template-columns:repeat(2,1fr)}}
.export-btn{display:inline-flex;align-items:center;justify-content:center;padding:11px 18px;border-radius:9px;background:var(--mint);color:#06232b;font-weight:800;text-decoration:none;border:1px solid var(--mint)}
.export-btn:hover{background:#a0f5df;transform:translateY(-1px)}

/* Mobile-first refinements: keep the desktop interface and all existing behaviour. */
:root{color-scheme:dark;--safe-bottom:env(safe-area-inset-bottom,0px)}
html{scroll-behavior:smooth;-webkit-text-size-adjust:100%;text-size-adjust:100%}
body{min-width:320px;overflow-x:hidden}
button,input,select,textarea,a{touch-action:manipulation}
button,.export-btn{min-height:44px}
input,select,textarea{min-height:44px;font-size:16px}
button:focus-visible,a:focus-visible,input:focus-visible,select:focus-visible,textarea:focus-visible{outline:2px solid var(--mint);outline-offset:2px}
.panel,.stat{min-width:0}
.tablewrap{-webkit-overflow-scrolling:touch;overscroll-behavior-x:contain}
.tools{min-width:0}
.tools>*{max-width:100%}
.modal{z-index:20}
.modalbox{overscroll-behavior:contain}
@media(max-width:900px){
  .layout{grid-template-columns:minmax(0,1fr)}
  .layout>aside{order:2}
  .layout>article{order:1}
  .head{align-items:flex-start}
  .tools{width:100%;display:grid;grid-template-columns:repeat(2,minmax(0,1fr))}
  .tools input,.tools select{width:100%!important}
}
@media(max-width:600px){
  .shell{padding:16px 12px calc(28px + var(--safe-bottom))}
  .top{align-items:flex-start;gap:10px;margin-bottom:16px}
  .top>div{width:100%}
  h1{font-size:clamp(25px,7vw,31px);line-height:1.15}
  h2{font-size:17px}
  .top .export-btn{flex:1 1 100%;width:100%}
  .top>.badge{align-self:flex-start}
  .stats{grid-template-columns:repeat(2,minmax(0,1fr));gap:8px;margin-bottom:12px}
  .stat{padding:12px;border-radius:12px}
  .stat strong{font-size:24px;line-height:1.2}
  .stat small{font-size:11px}
  .class-stats{grid-template-columns:repeat(2,minmax(0,1fr))}
  .panel{padding:13px;border-radius:13px}
  .tabs{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:6px;position:sticky;top:0;z-index:10;padding:7px 0;margin:0 0 10px;background:var(--bg)}
  .tab{padding:10px 5px;min-width:0;font-size:12px;line-height:1.2}
  .head{gap:10px}
  .tools{grid-template-columns:1fr 1fr;gap:7px}
  .formrow{align-items:stretch}
  .formrow label{min-width:100%;}
  .formrow button{width:100%}
  .form-section{padding:10px}
  .checks{grid-template-columns:1fr;max-height:240px}
  .check{min-height:44px;padding:10px}
  .actions{align-items:stretch}
  .actions button{flex:1 1 100%}
  /* Turn dense data tables into readable, labelled cards on small screens. */
  .tablewrap{overflow:visible}
  .tablewrap table,.tablewrap tbody{display:block;width:100%}
  .tablewrap thead{position:absolute;width:1px;height:1px;padding:0;margin:-1px;overflow:hidden;clip:rect(0,0,0,0);white-space:nowrap;border:0}
  .tablewrap tbody tr{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:0 12px;margin:0 0 10px;padding:8px 11px;background:#091f2a;border:1px solid var(--line);border-radius:11px;white-space:normal}
  .tablewrap tbody td{display:flex;flex-direction:column;justify-content:center;min-width:0;padding:8px 0;border:0;border-bottom:1px solid #24425066;white-space:normal;overflow-wrap:anywhere;font-size:13px}
  .tablewrap tbody td::before{display:block;margin-bottom:3px;color:var(--muted);font-size:9px;font-weight:800;letter-spacing:.08em;text-transform:uppercase}
  #eqrows tr td:nth-child(1){grid-column:1/-1}
  #eqrows tr td:nth-child(1)::before{content:'Equipment'}
  #eqrows tr td:nth-child(2)::before{content:'Catégorie'}
  #eqrows tr td:nth-child(3)::before{content:'Emprunt'}
  #eqrows tr td:nth-child(4)::before{content:'État'}
  #eqrows tr td:nth-child(5)::before{content:'Dernier TIV'}
  #eqrows tr td:nth-child(6)::before{content:'Emprunteur'}
  #eqrows tr td:nth-child(7){grid-column:1/-1;display:grid;grid-template-columns:1fr 1fr;gap:8px;padding-top:10px;border-bottom:0}
  #eqrows tr td:nth-child(7)::before{content:none}
  #eqrows tr td:nth-child(7) button{width:100%;padding:10px 6px;font-size:12px}
  #loanrows tr td:nth-child(1)::before{content:'Item'}
  #loanrows tr td:nth-child(2)::before{content:'Member'}
  #loanrows tr td:nth-child(3)::before{content:'Checked out'}
  #loanrows tr td:nth-child(4)::before{content:'À rendre le date'}
  #loanrows tr td:nth-child(5)::before{content:'Returned'}
  #loanrows tr td:nth-child(6){grid-column:1/-1;border-bottom:0;padding-top:10px}
  #loanrows tr td:nth-child(6)::before{content:none}
  #loanrows tr td:nth-child(6) button{width:100%}
  #mrows tr td:nth-child(1){grid-column:1/-1}
  #mrows tr td:nth-child(1)::before{content:'Member'}
  #mrows tr td:nth-child(2)::before{content:'Niveau de plongée'}
  #mrows tr td:nth-child(3)::before{content:'Niveau d’apnée'}
  #mrows tr td:nth-child(4)::before{content:'Équipe matériel'}
  #mrows tr td:nth-child(5)::before{content:'Qualification TIV'}
  #mrows tr td:nth-child(6)::before{content:'Status'}
  #mrows tr td:nth-child(7){grid-column:1/-1;border-bottom:0;padding-top:10px}
  #mrows tr td:nth-child(7)::before{content:none}
  #mrows tr td:nth-child(7) button{width:100%}
  #mrows select{min-width:0;width:100%;font-size:14px;padding:8px 5px}
  /* The category summary has many columns: keep it horizontally scrollable. */
  .panel .tablewrap:has(tbody:not(#eqrows):not(#loanrows):not(#mrows)){overflow-x:auto}
  .panel .tablewrap:has(tbody:not(#eqrows):not(#loanrows):not(#mrows)) table{display:table;min-width:620px}
  .panel .tablewrap:has(tbody:not(#eqrows):not(#loanrows):not(#mrows)) thead{position:static;width:auto;height:auto;margin:0;overflow:visible;clip:auto}
  .panel .tablewrap:has(tbody:not(#eqrows):not(#loanrows):not(#mrows)) tbody{display:table-row-group}
  .panel .tablewrap:has(tbody:not(#eqrows):not(#loanrows):not(#mrows)) tr{display:table-row;background:transparent;border:0;padding:0}
  .panel .tablewrap:has(tbody:not(#eqrows):not(#loanrows):not(#mrows)) td{display:table-cell;padding:10px;white-space:nowrap}
  .panel .tablewrap:has(tbody:not(#eqrows):not(#loanrows):not(#mrows)) td::before{content:none}
  .modal{align-items:end;padding:0}
  .modalbox{width:100%;max-height:92dvh;border-radius:18px 18px 0 0;padding:16px 13px calc(16px + var(--safe-bottom));border-bottom:0}
}
@media(max-width:380px){
  .tools{grid-template-columns:1fr}
  .tab{font-size:11px}
  .tablewrap tbody tr{grid-template-columns:minmax(0,1fr)}
  #eqrows tr td:nth-child(1),#eqrows tr td:nth-child(7),#loanrows tr td:nth-child(6),#mrows tr td:nth-child(1),#mrows tr td:nth-child(7){grid-column:1}
  #eqrows tr td:nth-child(7){grid-template-columns:1fr 1fr}
}
@media(prefers-reduced-motion:reduce){html{scroll-behavior:auto}*,*::before,*::after{transition:none!important;animation:none!important}}



/* Visual direction: practical dive-log interface, inspired by deep water, sea glass and chart markings. */
:root{
  --bg:#081b27;
  --p:#102b39;
  --line:#294653;
  --txt:#e8f0ed;
  --muted:#9aafb3;
  --mint:#79c7b5;
  --warn:#d9b879;
  --red:#d98b83;
  --ocean:#163b4b;
  --sand:#d6c6a5;
}
body{background:var(--bg);font-family:Inter,ui-sans-serif,system-ui,-apple-system,"Segoe UI",sans-serif;letter-spacing:.005em}
.shell{max-width:1460px}
.top{padding:0 0 18px;border-bottom:1px solid var(--line);margin-bottom:20px}
.eyebrow{color:var(--mint);font-size:10px;letter-spacing:.18em;font-weight:750}
.eyebrow span{color:var(--sand);padding:0 4px}
h1{font-size:clamp(27px,3vw,34px);font-weight:680;letter-spacing:-.04em;line-height:1.12}
h2{font-size:16px;font-weight:650;letter-spacing:-.015em}
h3{letter-spacing:.01em}
.stat,.panel{background:var(--p);border:1px solid var(--line);border-radius:8px;box-shadow:none}
.stat{padding:15px 16px;position:relative}
.stat:before{content:"";position:absolute;left:0;top:12px;bottom:12px;width:2px;background:var(--mint);opacity:.8}
.stat strong{font-size:27px;font-weight:650;letter-spacing:-.035em;font-variant-numeric:tabular-nums}
.stat small{font-size:11px;letter-spacing:.035em;text-transform:uppercase}
.panel{padding:18px}
.tabs{gap:0;border-bottom:1px solid var(--line);margin:2px 0 16px}
.tab{border-radius:0;background:transparent;color:var(--muted);border:0;border-bottom:2px solid transparent;padding:12px 18px;font-size:13px;font-weight:650}
.tab.active{background:transparent;color:var(--txt);border-bottom-color:var(--mint)}
button,.export-btn{border-radius:6px;background:var(--mint);color:#08232d;font-weight:700;box-shadow:none;transition:background .15s ease,border-color .15s ease}
button:hover,.export-btn:hover{background:#91d6c5;transform:none}
.secondary{background:#173746;color:#dce8e4;border:1px solid #365563}
.secondary:hover{background:#204657}
.export-btn{padding:10px 15px;border:1px solid var(--mint);font-size:12px;text-decoration:none}
input,select,textarea{background:#0b2230;border:1px solid #34515d;border-radius:6px;color:var(--txt)}
input::placeholder,textarea::placeholder{color:#718b94}
input:hover,select:hover,textarea:hover{border-color:#52717a}
input:focus,select:focus,textarea:focus{border-color:var(--mint);outline:2px solid #79c7b526;outline-offset:1px}
label{color:#c6d5d2;font-size:12px;font-weight:550}
.form-section{border:1px solid var(--line);border-radius:6px;background:#0d2532}
.form-section h3{color:var(--mint);font-size:12px;text-transform:uppercase;letter-spacing:.09em}
th{color:#a7bdbe;font-size:10px;letter-spacing:.11em;border-bottom-color:#3a5964}
td{border-bottom-color:#294653;font-size:13px}
tbody tr:hover td{background:#17374655}
.badge{border-radius:4px;background:#1a3b49;color:#c5d8d5;font-size:10px;letter-spacing:.025em}
.good{background:#1b4842;color:#a6dfd0}
.bad{background:#4b302f;color:#e8aaa1}
.warn{background:#493f2d;color:#e4ca94}
.notice{color:var(--mint)}
.check{background:#0b2230;border:1px solid #294653;border-radius:6px}
.modal{background:#031019d9;backdrop-filter:blur(3px)}
.modalbox{background:#102b39;border:1px solid #3a5964;border-radius:9px;box-shadow:0 18px 60px #0008}
.event{border-left-color:var(--mint)}
.empty{color:var(--muted)}
.export-btn:focus-visible,button:focus-visible{outline-color:var(--sand)}
@media(max-width:600px){
  .top{padding-bottom:14px}
  .panel{padding:13px}
  .tabs{border-bottom:1px solid var(--line);gap:0}
  .tab{font-size:11px;padding:12px 3px}
  .stat{border-radius:6px;padding:11px 12px}
  .stat strong{font-size:23px}
  .tablewrap tbody tr{background:#0b2532;border:1px solid #294653;border-radius:7px;box-shadow:none}
  .tablewrap tbody td:before{color:#8eaaaF;font-size:9px;letter-spacing:.09em}
  .modal{padding:0;align-items:end}
  .modalbox{border-radius:12px 12px 0 0;border-bottom:0;padding:17px 14px calc(17px + var(--safe-bottom));max-height:92vh}
}
@media(prefers-reduced-motion:reduce){*,*::before,*::after{scroll-behavior:auto!important;transition:none!important}}



/* Light-water palette: airy, calm and practical, with readable ink contrast. */
:root{
  color-scheme:light;
  --bg:#f2f8f7;
  --p:#ffffff;
  --line:#d5e5e2;
  --txt:#18343b;
  --muted:#668087;
  --mint:#2d8b7b;
  --warn:#a86b24;
  --red:#b65350;
  --ocean:#dcefeb;
  --sand:#c49a62;
}
body{background:var(--bg);color:var(--txt)}
.stat,.panel{background:#fff;border-color:var(--line);box-shadow:0 2px 8px #214a4510}
.stat:before{background:var(--mint)}
.eyebrow{color:#287d70}
.eyebrow span{color:#b18a55}
.muted{color:var(--muted)}
.tab{color:#668087}
.tab.active{color:#1e665c;border-bottom-color:#3a9b89}
button,.export-btn{background:#347f75;color:#fff;border-color:#347f75}
button:hover,.export-btn:hover{background:#286d64;color:#fff}
.secondary{background:#edf5f3;color:#315b5a;border:1px solid #cbded9}
.secondary:hover{background:#e2efeb}
input,select,textarea{background:#fbfdfc;border:1px solid #cbded9;color:#18343b}
input::placeholder,textarea::placeholder{color:#8aa0a2}
input:hover,select:hover,textarea:hover{border-color:#86b5aa}
input:focus,select:focus,textarea:focus{border-color:#398f80;outline:2px solid #398f8020;outline-offset:1px}
label{color:#49666b}
.form-section{border-color:var(--line);background:#f8fbfa}
.form-section h3{color:#347f75}
th{color:#668087;border-bottom-color:var(--line)}
td{border-bottom-color:#e4eeeb}
tbody tr:hover td{background:#f2f8f6}
.badge{background:#eaf2f0;color:#49666b}
.good{background:#e1f3eb;color:#287252}
.bad{background:#fae9e7;color:#a34340}
.warn{background:#fff2dc;color:#94601f}
.notice{color:#287d70}
.check{background:#f7fbfa;border:1px solid var(--line)}
.modal{background:#18343b66;backdrop-filter:blur(3px)}
.modalbox{background:#fff;border-color:var(--line);box-shadow:0 16px 48px #173a351f}
.event{border-left-color:#58a99a}
.empty{color:var(--muted)}
.export-btn:focus-visible,button:focus-visible{outline-color:#c49a62}
@media(max-width:600px){
  .tabs{background:var(--bg);border-bottom-color:var(--line)}
  .tablewrap tbody tr{background:#fff;border-color:var(--line)}
  .tablewrap tbody td:before{color:#668087}
}

</style></head><body><main class="shell"><header class="top"><div><div class="eyebrow">CLUB DE PLONGÉE <span aria-hidden="true">/</span> MATÉRIEL &amp; GESTION</div><h1>Gestion du club de plongée</h1><div class="muted">Gestion du matériel, des adhérents et des emprunts.</div></div><a href="/rusty-diving-club/api/export.xlsx" class="export-btn">↓ Exporter la sauvegarde Excel </a><span class="badge good">Espace local</span></header>
<section class="stats"><div class="stat"><small>Adhérents actifs</small><strong>__MEMBERS__</strong></div><div class="stat"><small>En stock</small><strong>__READY__</strong></div><div class="stat"><small>Emprunts en cours</small><strong>__LOANS__</strong></div><div class="stat"><small>À réparer</small><strong>__REPAIR__</strong></div><div class="stat"><small>Matériel total</small><strong>__EQ__</strong></div></section>
<section class="panel"><div class="head"><div><h2>Matériel par catégorie</h2><span class="muted small">« À réparer » décrit un état et peut concerner du matériel en cours de révision.</span></div></div><div class="tablewrap"><table><thead><tr><th>Catégorie</th><th>Total</th><th>En stock</th><th>Emprunté / en révision</th><th>À réparer</th><th>En attente de contrôle</th></tr></thead><tbody>__CATEGORY_STATS__</tbody></table></div></section>
<nav class="tabs"><button class="tab active" data-view="equipment">Matériel</button><button class="tab" data-view="loans">Emprunts et retours</button><button class="tab" data-view="members">Adhérents</button></nav>
<section class="view active" id="equipment"><div class="layout"><article class="panel"><div class="head"><div><h2>Inventaire du matériel</h2><span class="muted small">Recherchez un équipement pour le consulter ou enregistrer un TIV.</span></div><div class="tools"><input id="eqsearch" placeholder="Rechercher…" style="width:160px"><select id="eqfilter" style="width:150px"><option value="">Tous les états</option><option value="available">En stock</option><option value="checked_out">Emprunté</option><option value="in_revision">En révision</option><option value="needs_repair">À réparer</option><option value="awaiting_review">En attente de contrôle</option></select><select id="eqcategory" style="width:145px"><option value="">Toutes les catégories</option></select><select id="eqsize" style="width:110px"><option value="">Toutes les tailles</option></select><select id="eqsort" style="width:125px"><option value="asc">Nom A–Z</option><option value="desc">Nom Z–A</option></select></div></div><div class="tablewrap"><table><thead><tr><th>Équipement</th><th>Catégorie</th><th>Emprunt</th><th>État</th><th>Dernier TIV</th><th>Emprunteur</th><th></th></tr></thead><tbody id="eqrows"></tbody></table></div></article>
<aside class="panel"><h2>Enregistrer un équipement</h2><form id="eqform" class="form" style="margin-top:12px"><div class="form-section"><h3>Informations générales</h3><div class="form"><label>Nom<input name="name" id="eqname" required></label><label>Catégorie<select name="category_id" id="catselect"><option value="">Aucune catégorie</option></select></label><label>Marque<input name="brand" placeholder="ex. Aqualung, Scubapro"></label></div></div><div class="form-section"><h3>Caractéristiques de la catégorie</h3><div class="form"><label id="regulatorfield" hidden>Connexion du détendeur<select name="regulator_connection"><option value="">Non précisée</option><option value="DIN">DIN</option><option value="ETRIER">Étrier</option></select></label><label id="sizefield" hidden>Taille<input name="size" placeholder="ex. XS, M, L, XL"></label><div id="dynamicfields" class="form"><span class="muted small">Choisissez une catégorie pour afficher ses caractéristiques.</span></div></div></div><div class="form-section"><h3>Identification et entretien</h3><div class="form"><label>Numéro de série<input name="serial_number"></label><label>Date de caractéristique<input name="characteristic_date" type="date"></label><label>Responsable de l’entretien<select name="responsible_member_id" id="responsiblemember"><option value="">Non attribué</option></select></label></div></div><div class="form-section"><h3>Notes</h3><div class="form"><label>Description<textarea name="description" rows="2"></textarea></label><label>Commentaire<input name="comment" required value="Nouvel équipement enregistré"></label></div></div><button>Ajouter l’équipement</button><div class="notice" id="eqnotice"></div></form><hr style="border:0;border-top:1px solid var(--line);margin:17px 0"><h2 style="font-size:15px">Ajouter une catégorie</h2><form id="catform" class="formrow" style="margin-top:9px"><label>Nom<input name="name" required placeholder="ex. Détendeurs"></label><button>Ajouter</button></form><div class="formrow"><label>Configurer les champs de la catégorie<select id="fieldcat"><option value="">Choisir une catégorie…</option></select></label><button type="button" class="secondary" id="fieldconfig">Modifier les champs</button></div><div class="notice" id="catnotice"></div></aside></div></section>
<section class="view" id="loans"><div class="layout"><article class="panel"><div class="head"><h2>Registre des emprunts</h2><select id="loanfilter" style="width:150px"><option value="open">Emprunts en cours</option><option value="all">Tous les emprunts</option><option value="overdue">En retard</option></select></div><div class="tablewrap"><table><thead><tr><th>Équipement</th><th>Adhérent</th><th>Emprunté le</th><th>Date limite</th><th>Retourné le</th><th></th></tr></thead><tbody id="loanrows"></tbody></table></div></article><aside class="panel"><h2>Prêter du matériel</h2><form id="checkoutform" class="form" style="margin-top:12px"><label>Adhérent<input id="membersearch" list="memberoptions" autocomplete="off" placeholder="Saisissez le nom d’un adhérent…" required><datalist id="memberoptions"></datalist><input type="hidden" name="member_id" id="memberselect"></label><label>Catégorie de matériel<select id="checkoutcategory"><option value="">Toutes les catégories</option></select></label><label>Équipements disponibles (sélection multiple)<div id="checkitems" class="checks"></div></label><label>Date de retour (facultative)<input name="due_at" type="date"></label><label>Commentaire<input name="comment" required value="Matériel prêté"></label><button type="button" id="reviewcheckout">Vérifier la sélection</button><div id="checkoutreview" class="notice"></div><button id="confirmcheckout" hidden>Confirmer le prêt</button><div id="loannotice" class="notice"></div></form></aside></div></section>
<section class="view" id="members"><div class="layout"><article class="panel"><div class="head"><h2>Liste des adhérents</h2><input id="msearch" placeholder="Rechercher un adhérent…" style="max-width:190px"></div><form id="memberimportform" class="form" style="margin-bottom:14px"><label>Importer un fichier d’adhérents (.xlsx, .xls, .xlsb, .ods)<input type="file" name="file" accept=".xlsx,.xls,.xlsb,.ods" required></label><div class="muted small">Colonnes obligatoires : Nom adhérent, Prénom adhérent, Niveau FFESSM Plongée, Niveau FFESSM d'apnée. Les autres qualifications sont ignorées. Les adhérents existants sont identifiés par leur nom ; les niveaux reconnus complètent uniquement les champs vides.</div><button>Importer le fichier</button><div class="notice" id="memberimportnotice"></div></form><div class="tablewrap"><table><thead><tr><th>Adhérent</th><th>Niveau de plongée</th><th>Niveau d’apnée</th><th>Équipe matériel</th><th>Qualification TIV</th><th>Statut</th><th></th></tr></thead><tbody id="mrows"></tbody></table></div></article><aside class="panel"><h2>Ajouter un adhérent</h2><form id="mform" class="form" style="margin-top:12px"><label>Nom complet<input name="full_name" id="mname" required></label><p class="muted small">Seuls le nom et les qualifications de l’adhérent sont enregistrés. Aucune coordonnée n’est collectée.</p><label>Niveau de plongée<select name="diving_level"><option value="">Non renseigné</option>__LEVELS__</select></label><label>Niveau d’apnée<select name="apnea_level"><option value="">Non renseigné</option>__APNEA_LEVELS__</select></label><label class="check"><input type="checkbox" name="material" style="width:auto"> Membre de l’équipe matériel</label><label class="check"><input type="checkbox" name="tiv_qualified" style="width:auto"> Technicien TIV qualifié</label><button>Ajouter un adhérent</button><div class="notice" id="mnotice"></div></form></aside></div></section>
</main><div class="modal" id="modal"><div class="modalbox"><div class="head"><h2 id="modtitle">Historique du matériel</h2><button class="secondary" id="close">Fermer</button></div><div id="modbody"></div></div></div>
<script>
const levels=['N1','PN1','N2','PN2','N3','PN3','N4','PN4','E1','E2','E3','E4'];
const apneaLevels=['Débutant','Apnéiste (Indoor Freediver 1*)','Apnéiste en eau libre (Outdoor Freediver 1*)','Apnéiste confirmé (Indoor Freediver 2*)','MEF1','MEF2','IE2'];
let eq=[],mem=[],loans=[],cats=[],catFields={},selectedCheckoutItems=new Set();
const APP_BASE='/rusty-diving-club';
const $=x=>document.getElementById(x);
const esc=x=>String(x??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
const dt=x=>x?new Date(x).toLocaleString('fr-FR'):'—';
const dateOnly=x=>x?new Date(`${x}T00:00:00`).toLocaleDateString('fr-FR'):'—';
const localDateKey=()=>{const d=new Date();return `${d.getFullYear()}-${String(d.getMonth()+1).padStart(2,'0')}-${String(d.getDate()).padStart(2,'0')}`};
async function api(url,o={}){
  const headers={...(o.headers||{})};
  if(!(o.body instanceof FormData))headers['Content-Type']=headers['Content-Type']||'application/json';
  const path=url.startsWith('/')?`${APP_BASE}${url}`:`${APP_BASE}/${url}`;
  const r=await fetch(path,{...o,headers});
  const text=await r.text();
  let data=null;
  if(text){
    try{data=JSON.parse(text)}
    catch{
      if(!r.ok)throw Error(text);
      throw Error(`Réponse invalide du serveur (${r.status})`);
    }
  }
  if(!r.ok)throw Error(data?.error||(typeof data==='string'?data:`Échec de la requête (${r.status})`));
  return r.status===204?null:data;
}
function msg(id,t){$(id).textContent=t}
async function getCategoryFields(id){if(!id)return [];if(!catFields[id])catFields[id]=await api('/api/categories/'+id+'/attributes');return catFields[id]}
function renderAttributeFields(target,defs,values={}){
  const container=$(target);
  if(!defs.length){container.innerHTML='<span class="muted small">Aucune caractéristique spécifique à cette catégorie.</span>';return}
  container.innerHTML=defs.map(d=>{
    const v=values[d.field_key]??'';
    if(d.field_key==='owner'&&d.field_type==='select'&&(d.options||[]).includes('Membre')){
      return `<label>${esc(d.label)}<select name="attr_owner" data-owner-select><option value="">—</option>${d.options.map(o=>`<option value="${esc(o)}" ${String(v)===String(o)?'selected':''}>${esc(o)}</option>`).join('')}</select></label><label data-owner-member-field hidden>Adhérent responsable<select name="attr_owner_member_id" data-owner-member disabled><option value="">Choisir un adhérent…</option>${mem.map(m=>`<option value="${m.id}" ${values.owner_member_id===m.id?'selected':''}>${esc(m.full_name)}${m.active?'':' (inactif)'}</option>`).join('')}</select></label>`;
    }
    const input=d.field_type==='textarea'?`<textarea name="attr_${esc(d.field_key)}">${esc(v)}</textarea>`:d.field_type==='select'?`<select name="attr_${esc(d.field_key)}"><option value="">—</option>${(d.options||[]).map(o=>`<option value="${esc(o)}" ${String(v)===String(o)?'selected':''}>${esc(o)}</option>`).join('')}</select>`:d.field_type==='boolean'?`<input type="checkbox" name="attr_${esc(d.field_key)}" ${v===true?'checked':''} style="width:auto">`:`<input name="attr_${esc(d.field_key)}" type="${d.field_type==='number'?'number':d.field_type==='date'?'date':'text'}" value="${esc(v)}">`;
    return `<label>${esc(d.label)}${input}</label>`;
  }).join('');
  const ownerSelect=container.querySelector('[data-owner-select]');
  if(ownerSelect){
    const ownerField=container.querySelector('[data-owner-member-field]');
    const memberSelect=ownerField.querySelector('[data-owner-member]');
    const updateOwnerField=()=>{const show=ownerSelect.value==='Membre';ownerField.hidden=!show;memberSelect.disabled=!show;memberSelect.required=show};
    ownerSelect.addEventListener('change',updateOwnerField);
    updateOwnerField();
  }
}
function readAttributes(form){
  const out={};
  form.querySelectorAll('[name^="attr_"]').forEach(el=>{if(el.disabled)return;const k=el.name.slice(5);out[k]=el.type==='checkbox'?el.checked:el.value||null});
  return out;
}
function updateEquipmentFields(){let opt=$('catselect').selectedOptions[0],name=(opt?.textContent||'').toLowerCase();let isDetendeur=/détendeur|detendeur/.test(name),showConnection=/regulator/.test(name)&&!isDetendeur,isSized=/\b(bcds?|buoyancy|stabs?|gilets?|wetsuits?|wet suits?|drysuits?|dry suits?)\b/.test(name);$('regulatorfield').hidden=!showConnection;$('sizefield').hidden=!isSized;if(!showConnection)$('eqform').elements.regulator_connection.value='';if(!isSized)$('eqform').elements.size.value='';getCategoryFields($('catselect').value).then(d=>renderAttributeFields('dynamicfields',d)).catch(e=>msg('eqnotice',e.message))}
function borrow(s,tiv,postTiv,condition){if(s==='checked_out')return '<span class="badge warn">Emprunté</span>';if(s==='in_revision')return '<span class="badge bad">En révision</span>';if(condition==='needs_repair'||tiv==='NOK')return '<span class="badge bad">À réparer</span>';if(tiv==='À réviser')return '<span class="badge warn">En attente de contrôle</span>';if(postTiv==='À requalifier')return '<span class="badge warn">En attente de requalification</span>';return '<span class="badge good">En stock</span>'}
function cond(s){return s==='ready'?'<span class="badge good">Prêt</span>':'<span class="badge bad">À réparer</span>'}
function tivBadge(s){return s?`<span class="badge ${s==='OK'?'good':s==='À réviser'?'warn':'bad'}">${esc(s)}</span>`:'<span class="muted small">Non renseigné</span>'}

function renderEq(){
  let q=$('eqsearch').value.toLowerCase(),f=$('eqfilter').value;
  let a=eq.filter(x=>(x.name+' '+(x.brand||'')+' '+(x.size||'')+' '+(x.regulator_connection||'')+' '+(x.serial_number||'')+' '+(x.category_name||'')).toLowerCase().includes(q));if($('eqcategory').value)a=a.filter(x=>x.category_id===$('eqcategory').value);if($('eqsize').value)a=a.filter(x=>(x.size||'')===$('eqsize').value);a.sort((x,y)=>x.name.localeCompare(y.name,undefined,{sensitivity:'base'})*($('eqsort').value==='desc'?-1:1));
  if(f==='needs_repair')a=a.filter(x=>x.condition_status===f||x.tiv_status==='NOK');
  else if(f==='available')a=a.filter(x=>x.status==='available'&&x.condition_status==='ready'&&(!x.tiv_status||x.tiv_status==='OK')&&(!x.post_tiv_status||x.post_tiv_status==='OK'));
  else if(f==='awaiting_review')a=a.filter(x=>(x.tiv_status==='À réviser'||x.post_tiv_status==='À requalifier')&&x.status!=='in_revision');
  else if(f)a=a.filter(x=>x.status===f);
  $('eqrows').innerHTML=a.map(x=>`
    <tr>
      <td>
        <b>${esc(x.name)}</b>
        <div class="muted small">${esc(x.brand||'Marque non précisée')}${x.regulator_connection&&!/détendeur|detendeur/i.test(x.category_name||'')?' · '+esc(x.regulator_connection==='ETRIER'?'Étrier':x.regulator_connection):''}${x.size?' · Taille '+esc(x.size):''}</div>
        <div class="muted small">${esc(x.serial_number||'Aucun numéro de série')} · QR ${x.qr_uuid.slice(0,8)}</div>
      </td>
      <td>${esc(x.category_name||'—')}</td>
      <td>${borrow(x.status,x.tiv_status,x.post_tiv_status,x.condition_status)}</td>
      <td>${cond(x.condition_status)}</td>
      <td>${tivBadge(x.tiv_status)}</td>
      <td>${esc(x.current_member_name||'—')}<div class="muted small">${x.due_at?'À rendre le '+dateOnly(x.due_at):''}</div></td>
      <td style="white-space:nowrap">
        <button class="secondary" onclick="editEquipment('${x.id}')">Modifier</button>
        <button class="secondary" onclick="inspectEquipment('${x.id}')">Consulter / TIV</button>
      </td>
    </tr>`).join('')||'<tr><td colspan="7" class="empty">Aucun équipement trouvé.</td></tr>';
  let available=eq.filter(x=>x.status==='available'&&x.condition_status==='ready'&&(!x.tiv_status||x.tiv_status==='OK')&&(!x.post_tiv_status||x.post_tiv_status==='OK'));
  const availableIds=new Set(available.map(x=>x.id));
  selectedCheckoutItems=new Set([...selectedCheckoutItems].filter(id=>availableIds.has(id)));
  const category=$('checkoutcategory').value;
  const inCategory=available.filter(x=>!category||x.category_id===category);
  $('checkitems').innerHTML=inCategory.map(x=>`<label class="check"><input type="checkbox" name="equipment_ids" value="${x.id}" ${selectedCheckoutItems.has(x.id)?'checked':''}>${esc(x.name)} <span class="muted small">${esc(x.serial_number||'')}</span></label>`).join('')||'<span class="muted small">Aucun équipement disponible dans cette catégorie.</span>';
}

function renderMem(){
  let q=$('msearch').value.toLowerCase();
  $('mrows').innerHTML=mem.filter(x=>x.full_name.toLowerCase().includes(q)).map(x=>`
    <tr>
      <td><b>${esc(x.full_name)}</b></td>
      <td><select class="memberlevel" data-field="diving_level" data-id="${x.id}"><option value="" ${!x.diving_level?'selected':''}>—</option>${levels.map(l=>`<option value="${l}" ${x.diving_level===l?'selected':''}>${l}</option>`).join('')}</select></td>
      <td><select class="memberlevel" data-field="apnea_level" data-id="${x.id}"><option value="" ${!x.apnea_level?'selected':''}>—</option>${apneaLevels.map(l=>`<option value="${esc(l)}" ${x.apnea_level===l?'selected':''}>${esc(l)}</option>`).join('')}</select></td>
      <td>${x.material?'<span class="badge good">Équipe matériel</span>':'—'}</td>
      <td>${x.tiv_qualified?'<span class="badge good">Technicien TIV qualifié</span>':'—'}</td>
      <td>${x.active?'Actif':'Inactif'}</td>
      <td><button class="secondary" onclick="editMember('${x.id}')">Modifier</button></td>
    </tr>`).join('')||'<tr><td colspan="7" class="empty">Aucun adhérent.</td></tr>';
}

function renderLoans(){const f=$('loanfilter').value,today=localDateKey();const overdue=x=>x.due_at&&x.due_at<today;const a=loans.filter(x=>f==='all'||(f==='open'&&!x.returned_at)||(f==='overdue'&&!x.returned_at&&overdue(x)));$('loanrows').innerHTML=a.map(x=>`<tr><td>${esc(x.equipment_name)}<div class="muted small">Groupe ${x.loan_group_id.slice(0,8)}</div></td><td>${esc(x.member_name)}</td><td>${dt(x.checked_out_at)}</td><td>${dateOnly(x.due_at)}${!x.returned_at&&overdue(x)?' <span class="badge bad">En retard</span>':''}</td><td>${dt(x.returned_at)}</td><td>${x.returned_at?'':`<button onclick="returnItem('${x.id}')">Retourner</button>`}</td></tr>`).join('')||'<tr><td colspan="6" class="empty">Aucun emprunt trouvé.</td></tr>'}

async function refresh(){[eq,mem,loans,cats]=await Promise.all([api('/api/equipment'),api('/api/members'),api('/api/loans'),api('/api/categories')]);$('catselect').innerHTML='<option value="">Aucune catégorie</option>'+cats.map(x=>`<option value="${x.id}">${esc(x.name)}</option>`).join('');$('eqcategory').innerHTML='<option value="">Toutes les catégories</option>'+cats.map(x=>`<option value="${x.id}">${esc(x.name)}</option>`).join('');$('checkoutcategory').innerHTML='<option value="">Toutes les catégories</option>'+cats.map(x=>`<option value="${x.id}">${esc(x.name)}</option>`).join('');let sizes=[...new Set(eq.map(x=>x.size).filter(Boolean))].sort();$('eqsize').innerHTML='<option value="">Toutes les tailles</option>'+sizes.map(x=>`<option>${esc(x)}</option>`).join('');$('fieldcat').innerHTML='<option value="">Choisir une catégorie…</option>'+cats.map(x=>`<option value="${x.id}">${esc(x.name)}</option>`).join('');$('responsiblemember').innerHTML='<option value="">Non attribué</option>'+mem.filter(x=>x.active).map(x=>`<option value="${x.id}">${esc(x.full_name)}</option>`).join('');$('memberoptions').innerHTML=mem.filter(x=>x.active).map(x=>`<option value="${esc(x.full_name)}"></option>`).join('');renderEq();renderMem();renderLoans();updateEquipmentFields()}

document.querySelectorAll('.tab').forEach(b=>b.onclick=()=>{document.querySelectorAll('.tab,.view').forEach(x=>x.classList.remove('active'));b.classList.add('active');$(b.dataset.view).classList.add('active')});
$('eqsearch').oninput=renderEq;
$('eqfilter').onchange=renderEq;$('eqcategory').onchange=renderEq;$('eqsize').onchange=renderEq;$('eqsort').onchange=renderEq;
$('checkoutcategory').onchange=()=>{checkoutReviewed=false;$('confirmcheckout').hidden=true;renderEq()};
$('catselect').onchange=updateEquipmentFields;$('membersearch').oninput=()=>{checkoutReviewed=false;$('confirmcheckout').hidden=true;let m=mem.find(x=>x.active&&x.full_name.toLocaleLowerCase('fr-FR')=== $('membersearch').value.toLocaleLowerCase('fr-FR'));$('memberselect').value=m?m.id:''};$('membersearch').onchange=()=>{if(!$('memberselect').value)msg('loannotice','Sélectionnez un adhérent parmi les suggestions.')};
$('msearch').oninput=renderMem;
$('loanfilter').onchange=renderLoans;

$('eqform').onsubmit=async e=>{e.preventDefault();let p=Object.fromEntries(new FormData(e.target));p.category_id=p.category_id||null;p.brand=p.brand||null;p.regulator_connection=p.regulator_connection||null;p.size=p.size||null;p.description=p.description||null;p.serial_number=p.serial_number||null;p.attributes=readAttributes(e.target);p.responsible_member_id=p.responsible_member_id||null;p.characteristic_date=p.characteristic_date||null;try{await api('/api/equipment',{method:'POST',body:JSON.stringify(p)});e.target.reset();msg('eqnotice','Équipement enregistré.');await refresh()}catch(x){msg('eqnotice',x.message)}};
$('catform').onsubmit=async e=>{e.preventDefault();try{await api('/api/categories',{method:'POST',body:JSON.stringify(Object.fromEntries(new FormData(e.target)))});e.target.reset();msg('catnotice','Catégorie ajoutée.');await refresh()}catch(x){msg('catnotice',x.message)}};
$('mform').onsubmit=async e=>{e.preventDefault();let p=Object.fromEntries(new FormData(e.target));p.material=e.target.elements.material.checked;p.tiv_qualified=e.target.elements.tiv_qualified.checked;try{await api('/api/members',{method:'POST',body:JSON.stringify(p)});e.target.reset();msg('mnotice','Adhérent ajouté.');await refresh()}catch(x){msg('mnotice',x.message)}};
$('memberimportform').onsubmit=async e=>{
  e.preventDefault();
  try{
    const r=await api('/api/members/import',{method:'POST',body:new FormData(e.target)});
    msg('memberimportnotice',`Importés : ${r.imported} ; doublons ignorés : ${r.duplicates} ; lignes incomplètes ignorées : ${r.skipped}. Adhérents existants mis à jour : ${r.updated}. Niveaux de plongée inconnus laissés vides : ${r.unknown_diving_levels} ; niveaux d’apnée inconnus laissés vides : ${r.unknown_apnea_levels}.`);
    e.target.reset();
    await refresh();
  }catch(x){msg('memberimportnotice',x.message)}
};
$('mrows').onchange=async e=>{
  if(!e.target.matches('.memberlevel'))return;
  const field=e.target.dataset.field,id=e.target.dataset.id,value=e.target.value;
  try{
    await api('/api/members/'+id,{method:'PATCH',body:JSON.stringify({[field]:value})});
    const m=mem.find(x=>x.id===id);if(m)m[field]=value||null;
  }catch(x){alert(x.message);renderMem()}
};
let checkoutReviewed=false;
$('checkitems').onchange=()=>{checkoutReviewed=false;$('confirmcheckout').hidden=true;$('checkoutreview').textContent=''};
$('checkitems').addEventListener('change',e=>{
  if(!e.target.matches('input[name="equipment_ids"]'))return;
  if(e.target.checked)selectedCheckoutItems.add(e.target.value);
  else selectedCheckoutItems.delete(e.target.value);
});
$('reviewcheckout').onclick=()=>{
  const selected=[...selectedCheckoutItems].map(id=>eq.find(x=>x.id===id)?.name).filter(Boolean);
  if(!selected.length){msg('loannotice','Sélectionnez au moins un équipement.');return}
  if(!$('memberselect').value){msg('loannotice','Sélectionnez un adhérent parmi les suggestions.');return}
  checkoutReviewed=true;
  $('checkoutreview').textContent='Prêt à être prêté : '+selected.join(', ');
  $('confirmcheckout').hidden=false;
  $('reviewcheckout').textContent='Vérifier à nouveau';
};
$('checkoutform').onsubmit=async e=>{
  e.preventDefault();
  if(!checkoutReviewed){msg('loannotice','Vérifiez les équipements sélectionnés avant de confirmer.');return}
  const f=new FormData(e.target),ids=[...selectedCheckoutItems];
  if(!f.get('member_id')){msg('loannotice','Sélectionnez un adhérent parmi les suggestions.');return}
  if(!ids.length){msg('loannotice','Sélectionnez au moins un équipement.');return}
  const due=f.get('due_at');
  const p={member_id:f.get('member_id'),equipment_ids:ids,due_at:due||null,comment:f.get('comment')};
  try{
    const r=await api('/api/loans',{method:'POST',body:JSON.stringify(p)});
    msg('loannotice',r.loans.length+' équipement(s) prêté(s). Groupe '+r.loan_group_id.slice(0,8));
    e.target.reset();
    checkoutReviewed=false;
    selectedCheckoutItems.clear();
    $('confirmcheckout').hidden=true;
    $('checkoutreview').textContent='';
    $('memberselect').value='';
    $('membersearch').value='';
    await refresh();
  }catch(x){msg('loannotice',x.message)}
};
window.returnItem=id=>{
  const loan=loans.find(x=>x.id===id);
  if(!loan)return alert('Emprunt en cours introuvable.');
  $('modtitle').textContent='Retour de '+loan.equipment_name;
  $('modbody').innerHTML=`<form id="returnform" class="form"><p>Emprunté par <b>${esc(loan.member_name)}</b> depuis ${esc(dt(loan.checked_out_at))}.</p><label>État au retour<select name="condition_status"><option value="ready">Prêt à l’utilisation</option><option value="needs_repair">À réparer</option></select></label><p class="muted small">Les équipements nécessitant une intervention restent indisponibles jusqu’au démarrage explicite d’une révision.</p><label>Commentaire de retour (obligatoire)<textarea name="comment" rows="3" required>Retourné ; état vérifié.</textarea></label><div class="actions"><button>Confirmer le retour</button><button type="button" class="secondary" onclick="closeModal()">Annuler</button></div><div class="notice" id="returnnotice"></div></form>`;
  $('modal').classList.add('open');
  $('returnform').onsubmit=async e=>{
    e.preventDefault();
    const form=new FormData(e.target);
    try{await api('/api/loans/'+id+'/return',{method:'POST',body:JSON.stringify({comment:form.get('comment'),condition_status:form.get('condition_status')})});closeModal();await refresh()}
    catch(err){msg('returnnotice',err.message)}
  };
};
window.inspectEquipment=async id=>{
  try{
    const [x,events,tiv]=await Promise.all([api('/api/equipment/'+id),api('/api/equipment/'+id+'/history'),api('/api/equipment/'+id+'/tiv')]);
    const defs=x.category_id?await getCategoryFields(x.category_id):[];
    const fieldLabels=Object.fromEntries(defs.map(d=>[d.field_key,d.label]));
    const attributes=Object.entries(x.attributes||{}).filter(([key])=>key!=='owner_member_id').map(([key,value])=>{
      if(key==='owner'&&value==='Membre'){
        const owner=mem.find(m=>m.id===x.attributes.owner_member_id);
        return `<div><b>${esc(fieldLabels[key]||key)}:</b> ${esc(owner?.full_name||'Membre non trouvé')}</div>`;
      }
      return `<div><b>${esc(fieldLabels[key]||key)}:</b> ${esc(value??'—')}</div>`;
    }).join('')||'<span class="muted">Aucune caractéristique supplémentaire.</span>';
    const categoryName=x.category_name||'';
    const isRegulator=/détendeur|detendeur|regulator/i.test(categoryName);
    const isCylinder=/bouteille|cylinder/i.test(categoryName);
    const isStab=/stab|buoyancy/i.test(categoryName);
    const connectionInfo=/détendeur|detendeur/i.test(categoryName)?'':`<br><b>Connexion :</b> ${esc(x.regulator_connection==='ETRIER'?'Étrier':x.regulator_connection||'—')}`;
    const specificTivFields=isRegulator?`
      <label>Val. MP (bar)<input type="number" step="0.1" name="val_mp_bar"></label>
      <label>Indication pression manomètre<input type="number" step="0.1" name="gauge_pressure_indication"></label>
      <label>Flex 2e étage côté 1er étage<input name="second_stage_hose_first_stage"></label>
      <label>Flex 2e étage côté 2e étage<input name="second_stage_hose_second_stage"></label>
      <label>DS côté 1er étage<input name="ds_hose_first_stage"></label>
      <label>DS côté DS<input name="ds_hose_ds"></label>
      <label>Flex octo côté 1er étage<input name="octopus_hose_first_stage"></label>
      <label>Flex octo côté flex octo<input name="octopus_hose_octopus"></label>
      <label>Flex mano côté 1er étage<input name="gauge_hose_first_stage"></label>
      <label>Flex mano côté manomètre<input name="gauge_hose_gauge"></label>`:isCylinder?`
      <label>Présente dans la base FFESSM<select name="ffessm_database_ok"><option value="">—</option><option value="true">Oui</option><option value="false">Non</option></select></label>
      <label>Nom du technicien TIV<input name="tiv_technician"></label>
      <label>État après TIV (bouteille)<select name="post_tiv_status"><option value="">—</option><option value="OK">OK</option><option value="À requalifier">À requalifier</option></select></label>
      <label>Réparations extérieures<textarea name="external_repairs" rows="2"></textarea></label>
      <label>Réparations intérieures<textarea name="internal_repairs" rows="2"></textarea></label>`:isStab?`
      <label>Crochet octopus présent<select name="octo_hook"><option value="">—</option><option value="true">Oui</option><option value="false">Non</option></select></label>
      <label>Purges fonctionnelles<select name="functional_dumps"><option value="">—</option><option value="true">Oui</option><option value="false">Non</option></select></label>
      <label>FEN STOP fonctionnel<select name="fen_stop_functional"><option value="">—</option><option value="true">Oui</option><option value="false">Non</option></select></label>
      <label>Marquage OK<select name="marking_ok"><option value="">—</option><option value="true">Oui</option><option value="false">Non</option></select></label>
      <label>État général<select name="general_condition"><option value="">—</option><option>Usée</option><option>Moyenne</option><option>Bonne</option><option>Neuve</option></select></label>
      <label>Tient la pression 30 min<select name="holds_pressure_30min"><option value="">—</option><option value="true">Oui</option><option value="false">Non</option></select></label>`:'';
    const tivFieldLabels={
      val_mp_bar:'Val. MP (bar)',gauge_pressure_indication:'Indication pression manomètre',
      second_stage_hose_first_stage:'Flex 2e étage côté 1er étage',second_stage_hose_second_stage:'Flex 2e étage côté 2e étage',
      ds_hose_first_stage:'DS côté 1er étage',ds_hose_ds:'DS côté DS',
      octopus_hose_first_stage:'Flex octo côté 1er étage',octopus_hose_octopus:'Flex octo côté flex octo',
      gauge_hose_first_stage:'Flex mano côté 1er étage',gauge_hose_gauge:'Flex mano côté manomètre',
      ffessm_database_ok:'Présente dans la base FFESSM',tiv_technician:'Nom du technicien TIV',
      post_tiv_status:'État après TIV (bouteille)',external_repairs:'Réparations extérieures',internal_repairs:'Réparations intérieures',
      octo_hook:'Crochet octopus présent',functional_dumps:'Purges fonctionnelles',fen_stop_functional:'FEN STOP fonctionnel',
      marking_ok:'Marquage OK',general_condition:'État général',holds_pressure_30min:'Tient la pression 30 min'
    };
    $('modtitle').textContent=x.name+' — détails de l’équipement';
    const revisionForm=x.status==='checked_out'
        ? '<p class="muted">Retour de this item before starting or completing a revision.</p>'
        : x.status==='in_revision'
          ? `<form id="completerevisionform" class="form"><p>La fin de la révision marque l’équipement comme prêt, le remet en stock et ajoute une entrée de changement de statut TIV sans modifier l’historique précédent.</p><label>Travaux de révision effectués (obligatoire, enregistrés dans l’historique)<textarea name="comment" rows="2" required maxlength="2000" placeholder="Décrivez le contrôle ou la réparation effectuée"></textarea></label><button>Terminer la révision et remettre en stock</button><div class="notice" id="revisionnotice"></div></form>`
          : `<form id="startrevisionform" class="form"><p>Le démarrage de la révision retire l’équipement du stock. L’entrée TIV existante est conservée dans l’historique jusqu’à l’enregistrement du nouveau statut à la fin de la révision.</p><label>Motif de la révision (obligatoire, enregistré dans l’historique)<textarea name="comment" rows="2" required maxlength="2000" placeholder="Décrivez pourquoi cet équipement doit être révisé"></textarea></label><button>Démarrer la révision</button><div class="notice" id="revisionnotice"></div></form>`;
      const conditionForm=x.status==='checked_out'
        ? '<p class="muted">Retour de this item before changing its physical condition.</p>'
        : `<form id="conditionform" class="form"><label>État physique<select name="condition_status"><option value="ready" ${x.condition_status==='ready'?'selected':''}>Prêt à l’utilisation</option><option value="needs_repair" ${x.condition_status==='needs_repair'?'selected':''}>À réparer</option></select></label><p class="muted small">Utilisez l’action de révision pour retirer l’équipement du stock pendant l’intervention.</p><label>Modification de l’état (obligatoire, enregistrée dans l’historique)<textarea name="comment" rows="2" required maxlength="2000" placeholder="Décrivez l’état ou la réparation"></textarea></label><button>Enregistrer l’état et l’événement</button><div class="notice" id="conditionnotice"></div></form>`;
      $('modbody').innerHTML=`
      <p>${borrow(x.status,x.tiv_status,x.post_tiv_status,x.condition_status)} ${cond(x.condition_status)} ${x.tiv_status?`<span class="badge ${x.tiv_status==='OK'?'good':x.tiv_status==='À réviser'?'warn':'bad'}">Dernier TIV: ${esc(x.tiv_status)}</span>`:''} ${x.post_tiv_status&&x.post_tiv_status!=='OK'?`<span class="badge warn">${esc(x.post_tiv_status)}</span>`:''}</p>
      <div class="layout">
        <section><h3>Informations sur l’équipement</h3>
          <p><b>Catégorie:</b> ${esc(x.category_name||'—')}<br><b>Marque :</b> ${esc(x.brand||'—')}${connectionInfo}<br><b>Taille :</b> ${esc(x.size||'—')}<br><b>Numéro de série:</b> ${esc(x.serial_number||'—')}<br><b>UUID du QR code :</b> ${esc(x.qr_uuid)}<br><b>État physique:</b> ${esc(x.condition_status==='ready'?'Prêt':'À réparer')}<br><b>Date de caractéristique:</b> ${esc(x.characteristic_date||'—')}<br><b>Responsable :</b> ${esc(mem.find(m=>m.id===x.responsible_member_id)?.full_name||'—')}<br><b>Emprunteur actuel :</b> ${esc(x.current_member_name||'—')}<br><b>Emprunté le :</b> ${esc(x.current_checked_out_at?dt(x.current_checked_out_at):'—')}<br><b>Date limite :</b> ${esc(dateOnly(x.due_at))}<br><b>Enregistré le :</b> ${esc(dt(x.created_at))}<br><b>Dernière mise à jour :</b> ${esc(dt(x.updated_at))}<br><b>Description :</b> ${esc(x.description||'—')}</p>
          <h4>Other characteristics</h4><div>${attributes}</div>
          <p><button class="secondary" onclick="editEquipment('${x.id}')">Modifier l’équipement</button></p>
        </section>
        <section><h3>Historique des contrôles TIV</h3>
          <form id="tivform" class="form">
            <h4>Ajouter un contrôle TIV</h4>
            <label>Date<input type="date" name="inspection_date" required></label>
            ${specificTivFields}
            <label>Commentaires<textarea name="comments" rows="2"></textarea></label>
            <label>Statut après TIV<select name="status_after_tiv" required><option value="OK">OK</option><option value="NOK">NOK</option><option value="À réviser">À réviser</option></select></label>
            <button>Enregistrer le contrôle TIV</button><div class="notice" id="tivnotice"></div>
          </form>
          <div class="tablewrap"><table><thead><tr><th>Date / événement / statut</th><th>Champs de contrôle</th><th>Commentaires</th></tr></thead><tbody>
          ${tiv.map(t=>`<tr><td>${esc(t.inspection_date)}<br><span class="muted small">${t.entry_type==='status_change'?'Changement de statut':'Contrôle TIV'}</span><br>${tivBadge(t.status_after_tiv)}</td><td>${Object.entries(tivFieldLabels).filter(([key])=>t[key]!==null&&t[key]!==undefined&&t[key]!=='').map(([key,label])=>`<div><b>${esc(label)}:</b> ${esc(typeof t[key]==='boolean'?(t[key]?'Oui':'Non'):t[key])}</div>`).join('')||'—'}</td><td>${esc(t.comments||'—')}</td></tr>`).join('')||'<tr><td colspan="3" class="empty">Aucun contrôle TIV enregistré.</td></tr>'}
          </tbody></table></div>
        </section>
      </div>
      <hr style="border:0;border-top:1px solid var(--line);margin:16px 0"><h3>Gestion des révisions</h3>
      ${revisionForm}
      <h3>État physique history</h3>
      ${conditionForm}
      <h3>Historique des événements du matériel</h3>
      ${events.map(v=>`<div class="event"><b>${esc(v.event_type.replaceAll('_',' '))}</b><span class="muted small">${dt(v.occurred_at)}</span><div>${esc(v.comment)}</div></div>`).join('')||'<p class="muted">Aucun historique pour le moment.</p>'}`;
    $('modal').classList.add('open');
    const startRevisionForm=$('startrevisionform');
    if(startRevisionForm)startRevisionForm.onsubmit=async e=>{
      e.preventDefault();
      const form=new FormData(e.target);
      try{await api('/api/equipment/'+id+'/revision/start',{method:'POST',body:JSON.stringify({comment:form.get('comment')})});await refresh();await inspectEquipment(id)}
      catch(err){msg('revisionnotice',err.message)}
    };
    const completeRevisionForm=$('completerevisionform');
    if(completeRevisionForm)completeRevisionForm.onsubmit=async e=>{
      e.preventDefault();
      const form=new FormData(e.target);
      try{await api('/api/equipment/'+id+'/revision/complete',{method:'POST',body:JSON.stringify({comment:form.get('comment')})});await refresh();await inspectEquipment(id)}
      catch(err){msg('revisionnotice',err.message)}
    };
    const conditionFormElement=$('conditionform');
    if(conditionFormElement)conditionFormElement.onsubmit=async e=>{
      e.preventDefault();
      const form=new FormData(e.target);
      try{await api('/api/equipment/'+id+'/condition',{method:'PATCH',body:JSON.stringify({condition_status:form.get('condition_status'),comment:form.get('comment')})});await refresh();await inspectEquipment(id)}
      catch(err){msg('conditionnotice',err.message)}
    };
    $('tivform').onsubmit=async e=>{
      e.preventDefault();
      const f=new FormData(e.target),p=Object.fromEntries(f);
      for(const key of ['val_mp_bar','gauge_pressure_indication'])p[key]=f.get(key)?Number(f.get(key)):null;
      for(const key of ['ffessm_database_ok','octo_hook','functional_dumps','fen_stop_functional','marking_ok','holds_pressure_30min']){
        const value=f.get(key);
        p[key]=value===null||value===''?null:value==='true';
      }
      for(const key of ['second_stage_hose_first_stage','second_stage_hose_second_stage','ds_hose_first_stage','ds_hose_ds','octopus_hose_first_stage','octopus_hose_octopus','gauge_hose_first_stage','gauge_hose_gauge','tiv_technician','post_tiv_status','external_repairs','internal_repairs','general_condition','comments']){
        p[key]=f.get(key)||null;
      }
      try{await api('/api/equipment/'+id+'/tiv',{method:'POST',body:JSON.stringify(p)});await refresh();await inspectEquipment(id)}
      catch(err){msg('tivnotice',err.message)}
    };
  }catch(e){alert(e.message)}
};
$('fieldconfig').onclick=async()=>{let id=$('fieldcat').value;if(!id)return alert('Choisissez d’abord une catégorie');try{let defs=await getCategoryFields(id);$('modtitle').textContent='Configurer les caractéristiques de la catégorie';$('modbody').innerHTML=`<p class="muted small">Définitions des champs JSON. Types : texte, nombre, date, booléen, liste, zone de texte. Les options des listes sont stockées dans le tableau « options ».</p><textarea id="fieldjson" rows="14" style="width:100%;font-family:monospace">${esc(JSON.stringify(defs.map(({id,...f})=>f),null,2))}</textarea><div class="actions"><button id="savefields">Enregistrer les champs</button></div><div class="notice" id="fieldnotice"></div>`;$('modal').classList.add('open');$('savefields').onclick=async()=>{try{let parsed=JSON.parse($('fieldjson').value);catFields[id]=await api('/api/categories/'+id+'/attributes',{method:'PUT',body:JSON.stringify(parsed)});if($('catselect').value===id)renderAttributeFields('dynamicfields',catFields[id]);msg('fieldnotice','Champs de catégorie enregistrés.')}catch(e){msg('fieldnotice',e.message)}}}catch(e){alert(e.message)}};
$('close').onclick=()=>$('modal').classList.remove('open');

window.closeModal=()=>$('modal').classList.remove('open');

window.editEquipment=async id=>{
  const x=eq.find(e=>e.id===id);
  if(!x)return alert('Équipement introuvable');
  $('modtitle').textContent='Modifier l’équipement';
  $('modbody').innerHTML=`
    <form id="eqeditform" class="form">
      <div class="form-section"><h3>Informations générales</h3><div class="form">
        <label>Nom<input name="name" required maxlength="160" value="${esc(x.name)}"></label>
        <label>Catégorie<select name="category_id" id="editcatselect">
          <option value="">Aucune catégorie</option>
          ${cats.map(c=>`<option value="${c.id}" ${x.category_id===c.id?'selected':''}>${esc(c.name)}</option>`).join('')}
        </select></label>
        <label>Marque<input name="brand" maxlength="120" value="${esc(x.brand||'')}"></label>
      </div></div>
      <div class="form-section"><h3>Caractéristiques de la catégorie</h3><div class="form">
        <label id="editregulatorfield" hidden>Connexion du détendeur
          <select name="regulator_connection">
            <option value="">Non précisée</option>
            <option value="DIN" ${x.regulator_connection==='DIN'?'selected':''}>DIN</option>
            <option value="ETRIER" ${x.regulator_connection==='ETRIER'?'selected':''}>Étrier</option>
          </select>
        </label>
        <label id="editsizefield" hidden>Taille<input name="size" maxlength="40" value="${esc(x.size||'')}"></label>
        <div id="editdynamicfields" class="form"><span class="muted small">Chargement des caractéristiques…</span></div>
      </div></div>
      <div class="form-section"><h3>Identification et entretien</h3><div class="form">
        <label>Numéro de série<input name="serial_number" value="${esc(x.serial_number||'')}"></label>
        <label>Date de caractéristique<input name="characteristic_date" type="date" value="${esc(x.characteristic_date||'')}"></label>
        <label>Responsable de l’entretien<select name="responsible_member_id"><option value="">Non attribué</option>${mem.map(m=>`<option value="${m.id}" ${x.responsible_member_id===m.id?'selected':''}>${esc(m.full_name)}</option>`).join('')}</select></label>
      </div></div>
      <div class="form-section"><h3>Notes</h3><div class="form">
        <label>Description<textarea name="description" rows="2">${esc(x.description||'')}</textarea></label>
        <label>Commentaire (obligatoire, enregistré dans l’historique)<input name="comment" required value="Informations mises à jour" maxlength="2000"></label>
      </div></div>
      <div class="actions">
        <button>Enregistrer les modifications</button>
        <button type="button" class="secondary" onclick="closeModal()">Annuler</button>
      </div>
      <div class="notice" id="eqeditnotice"></div>
    </form>`;
  $('modal').classList.add('open');
  const cat=$('editcatselect');
  const toggle=clear=>{
    const opt=cat.selectedOptions[0],name=(opt?.textContent||'').toLowerCase();
    const isDetendeur=/détendeur|detendeur/.test(name),isReg=/regulator/.test(name)&&!isDetendeur;
    const isSized=/\b(bcds?|buoyancy|stabs?|gilets?|wetsuits?|wet suits?|drysuits?|dry suits?)\b/.test(name);
    $('editregulatorfield').hidden=!isReg;
    $('editsizefield').hidden=!isSized;
    if(clear&&!isReg)$('editregulatorfield').querySelector('select').value='';
    if(clear&&!isSized)$('editsizefield').querySelector('input').value='';
  };
  cat.onchange=()=>{toggle(true);getCategoryFields(cat.value).then(d=>renderAttributeFields('editdynamicfields',d,{})).catch(e=>alert(e.message))};
  toggle(false);getCategoryFields(cat.value).then(d=>renderAttributeFields('editdynamicfields',d,x.attributes||{})).catch(e=>alert(e.message));
  $('eqeditform').onsubmit=async e=>{
    e.preventDefault();
    const p=Object.fromEntries(new FormData(e.target));
    p.category_id=p.category_id||null;
    p.brand=p.brand||null;
    p.regulator_connection=p.regulator_connection||null;
    p.size=p.size||null;
    p.description=p.description||null;
    p.serial_number=p.serial_number||null;p.attributes=readAttributes(e.target);p.responsible_member_id=p.responsible_member_id||null;p.characteristic_date=p.characteristic_date||null;
    try{
      await api('/api/equipment/'+id,{method:'PUT',body:JSON.stringify(p)});
      closeModal();
      await refresh();
    }catch(err){$('eqeditnotice').textContent=err.message}
  };
};

window.editMember=async id=>{
  const m=mem.find(x=>x.id===id);
  if(!m)return alert('Adhérent introuvable');
  $('modtitle').textContent='Modifier l’adhérent';
  $('modbody').innerHTML=`
    <form id="memeditform" class="form">
      <label>Nom complet<input name="full_name" required maxlength="160" value="${esc(m.full_name)}"></label>
      <label>Niveau de plongée<select name="diving_level">
        <option value="" ${!m.diving_level?'selected':''}>Non renseigné</option>
        ${levels.map(l=>`<option value="${l}" ${m.diving_level===l?'selected':''}>${l}</option>`).join('')}
      </select></label>
      <label>Niveau d’apnée<select name="apnea_level">
        <option value="" ${!m.apnea_level?'selected':''}>Non renseigné</option>
        ${apneaLevels.map(l=>`<option value="${esc(l)}" ${m.apnea_level===l?'selected':''}>${esc(l)}</option>`).join('')}
      </select></label>
      <label class="check" style="display:flex;gap:8px;align-items:center"><input type="checkbox" name="active" ${m.active?'checked':''} style="width:auto"> Adhérent actif</label><label class="check" style="display:flex;gap:8px;align-items:center"><input type="checkbox" name="material" ${m.material?'checked':''} style="width:auto"> Membre de l’équipe matériel</label><label class="check" style="display:flex;gap:8px;align-items:center"><input type="checkbox" name="tiv_qualified" ${m.tiv_qualified?'checked':''} style="width:auto"> Technicien TIV qualifié</label>
      <div class="actions">
        <button>Enregistrer les modifications</button>
        <button type="button" class="secondary" onclick="closeModal()">Annuler</button>
      </div>
      <div class="notice" id="memeditnotice"></div>
    </form>`;
  $('modal').classList.add('open');
  $('memeditform').onsubmit=async e=>{
    e.preventDefault();
    const f=new FormData(e.target);
    const p={full_name:f.get('full_name'),diving_level:f.get('diving_level'),apnea_level:f.get('apnea_level'),active:f.get('active')==='on',material:f.get('material')==='on',tiv_qualified:f.get('tiv_qualified')==='on'};
    try{
      await api('/api/members/'+id,{method:'PATCH',body:JSON.stringify(p)});
      closeModal();
      await refresh();
    }catch(err){$('memeditnotice').textContent=err.message}
  };
};

refresh().catch(e=>alert('Impossible de charger l’application : '+e.message));
</script></body></html>"###;
 let html=html.replace("__MEMBERS__",&members.to_string()).replace("__READY__",&ready.to_string()).replace("__LOANS__",&loans.to_string()).replace("__REPAIR__",&repair.to_string()).replace("__EQ__",&eq.to_string()).replace("__CATEGORY_STATS__",&category_stats).replace("__LEVELS__",&levels).replace("__APNEA_LEVELS__",&apnea_levels);
 Ok(Html(html))
}

pub async fn list_equipment(State(s):State<AppState>)->Result<Json<Vec<Equipment>>,AppError>{Ok(Json(sqlx::query_as::<_,Equipment>(&format!("{EQ_SELECT} ORDER BY e.name")).fetch_all(&s.db).await?))}
pub async fn get_equipment(State(s):State<AppState>,Path(id):Path<Uuid>)->Result<Json<Equipment>,AppError>{Ok(Json(sqlx::query_as::<_,Equipment>(&format!("{EQ_SELECT} WHERE e.id=$1")).bind(id).fetch_optional(&s.db).await?.ok_or(AppError::NotFound)?))}
pub async fn create_equipment(State(s):State<AppState>,Json(i):Json<NewEquipment>)->Result<(StatusCode,Json<Equipment>),AppError>{i.validate().map_err(|e|AppError::BadRequest(e.to_string()))?;if let Some(connection)=i.regulator_connection.as_deref(){if !["DIN","ETRIER"].contains(&connection){return Err(AppError::BadRequest("regulator_connection must be DIN or ETRIER".into()))}}let comment=i.comment.as_deref().unwrap_or("Equipment registered");check_comment(comment)?;let attributes=if i.attributes.is_object(){i.attributes.clone()}else{serde_json::json!({})};let mut tx=s.db.begin().await?;let id:Uuid=sqlx::query_scalar("INSERT INTO equipment(name,category_id,brand,regulator_connection,size,description,serial_number,attributes,responsible_member_id,characteristic_date) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) RETURNING id").bind(i.name.trim()).bind(i.category_id).bind(i.brand.as_deref().map(str::trim).filter(|v|!v.is_empty())).bind(i.regulator_connection.as_deref()).bind(i.size.as_deref().map(str::trim).filter(|v|!v.is_empty())).bind(i.description).bind(i.serial_number).bind(&attributes).bind(i.responsible_member_id).bind(i.characteristic_date).fetch_one(&mut *tx).await?;sqlx::query("INSERT INTO equipment_events(equipment_id,event_type,to_state,comment) VALUES($1,'registered',jsonb_build_object('condition_status','ready','brand',$2,'regulator_connection',$3,'size',$4),$5)").bind(id).bind(i.brand.as_deref()).bind(i.regulator_connection.as_deref()).bind(i.size.as_deref()).bind(comment.trim()).execute(&mut *tx).await?;tx.commit().await?;let row=sqlx::query_as::<_,Equipment>(&format!("{EQ_SELECT} WHERE e.id=$1")).bind(id).fetch_one(&s.db).await?;Ok((StatusCode::CREATED,Json(row)))}
pub async fn list_categories(State(s):State<AppState>)->Result<Json<Vec<Category>>,AppError>{Ok(Json(sqlx::query_as::<_,Category>("SELECT id,name,description FROM equipment_categories ORDER BY name").fetch_all(&s.db).await?))}
pub async fn create_category(State(s):State<AppState>,Json(i):Json<NewCategory>)->Result<(StatusCode,Json<Category>),AppError>{if i.name.trim().is_empty()||i.name.len()>100{return Err(AppError::BadRequest("Le nom de la catégorie est obligatoire (100 caractères maximum)".into()))}let row=sqlx::query_as::<_,Category>("INSERT INTO equipment_categories(name,description) VALUES($1,$2) RETURNING id,name,description").bind(i.name.trim()).bind(i.description).fetch_one(&s.db).await?;Ok((StatusCode::CREATED,Json(row)))}
pub async fn equipment_history(State(s):State<AppState>,Path(id):Path<Uuid>)->Result<Json<Vec<EquipmentEvent>>,AppError>{let exists:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM equipment WHERE id=$1)").bind(id).fetch_one(&s.db).await?;if !exists{return Err(AppError::NotFound)}Ok(Json(sqlx::query_as::<_,EquipmentEvent>("SELECT id,equipment_id,loan_id,event_type,from_state,to_state,comment,occurred_at FROM equipment_events WHERE equipment_id=$1 ORDER BY occurred_at DESC").bind(id).fetch_all(&s.db).await?))}
pub async fn equipment_tiv_inspections(State(s):State<AppState>,Path(id):Path<Uuid>)->Result<Json<Vec<TivInspection>>,AppError>{
    let exists:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM equipment WHERE id=$1)").bind(id).fetch_one(&s.db).await?;
    if !exists{return Err(AppError::NotFound)}
    let rows=sqlx::query_as::<_,TivInspection>(&format!("{TIV_SELECT} WHERE equipment_id=$1 ORDER BY inspection_date DESC,created_at DESC,id DESC")).bind(id).fetch_all(&s.db).await?;
    Ok(Json(rows))
}

pub async fn create_tiv_inspection(State(s):State<AppState>,Path(id):Path<Uuid>,Json(i):Json<NewTivInspection>)->Result<(StatusCode,Json<TivInspection>),AppError>{
    validate_tiv_status(&i.status_after_tiv)?;
    let mut tx=s.db.begin().await?;
    let category_name:Option<Option<String>>=sqlx::query_scalar("SELECT c.name FROM equipment e LEFT JOIN equipment_categories c ON c.id=e.category_id WHERE e.id=$1 FOR UPDATE OF e").bind(id).fetch_optional(&mut *tx).await?;
    let category_name=category_name.ok_or(AppError::NotFound)?;
    let family=tiv_family(category_name.as_deref());
    validate_tiv_details(&i,family)?;
    let on_loan:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM loans WHERE equipment_id=$1 AND returned_at IS NULL)").bind(id).fetch_one(&mut *tx).await?;
    if on_loan{return Err(AppError::Conflict("TIV cannot be recorded while the equipment is checked out".into()))}
    let row=insert_tiv_inspection(&mut tx,id,i,family).await?;
    update_equipment_tiv_condition(&mut tx,id,&row.status_after_tiv).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED,Json(row)))
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum TivFamily { Generic, Regulator, Cylinder, Stab }

fn tiv_family(category_name:Option<&str>)->TivFamily {
    match equipment_class(category_name) {
        EquipmentClass::Regulator=>TivFamily::Regulator,
        EquipmentClass::Stab=>TivFamily::Stab,
        EquipmentClass::Cylinder=>TivFamily::Cylinder,
        EquipmentClass::Other=>TivFamily::Generic,
    }
}

async fn insert_tiv_inspection(tx:&mut sqlx::Transaction<'_,sqlx::Postgres>,equipment_id:Uuid,i:NewTivInspection,family:TivFamily)->Result<TivInspection,AppError>{
    let inspection_id:Uuid=sqlx::query_scalar("INSERT INTO equipment_tiv_inspections(equipment_id,inspection_date,comments,status_after_tiv) VALUES($1,$2,$3,$4) RETURNING id")
        .bind(equipment_id).bind(i.inspection_date).bind(i.comments).bind(&i.status_after_tiv).fetch_one(&mut **tx).await?;
    match family {
        TivFamily::Generic=>{},
        TivFamily::Regulator=>{
            sqlx::query("INSERT INTO equipment_tiv_regulator_details(inspection_id,val_mp_bar,gauge_pressure_indication,second_stage_hose_first_stage,second_stage_hose_second_stage,ds_hose_first_stage,ds_hose_ds,octopus_hose_first_stage,octopus_hose_octopus,gauge_hose_first_stage,gauge_hose_gauge) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)")
                .bind(inspection_id).bind(i.val_mp_bar).bind(i.gauge_pressure_indication)
                .bind(i.second_stage_hose_first_stage).bind(i.second_stage_hose_second_stage)
                .bind(i.ds_hose_first_stage).bind(i.ds_hose_ds).bind(i.octopus_hose_first_stage)
                .bind(i.octopus_hose_octopus).bind(i.gauge_hose_first_stage).bind(i.gauge_hose_gauge)
                .execute(&mut **tx).await?;
        },
        TivFamily::Cylinder=>{
            sqlx::query("INSERT INTO equipment_tiv_cylinder_details(inspection_id,ffessm_database_ok,tiv_technician,post_tiv_status,external_repairs,internal_repairs) VALUES($1,$2,$3,$4,$5,$6)")
                .bind(inspection_id).bind(i.ffessm_database_ok).bind(i.tiv_technician).bind(i.post_tiv_status)
                .bind(i.external_repairs).bind(i.internal_repairs).execute(&mut **tx).await?;
        },
        TivFamily::Stab=>{
            sqlx::query("INSERT INTO equipment_tiv_stab_details(inspection_id,octo_hook,functional_dumps,fen_stop_functional,marking_ok,general_condition,holds_pressure_30min) VALUES($1,$2,$3,$4,$5,$6,$7)")
                .bind(inspection_id).bind(i.octo_hook).bind(i.functional_dumps).bind(i.fen_stop_functional)
                .bind(i.marking_ok).bind(i.general_condition).bind(i.holds_pressure_30min)
                .execute(&mut **tx).await?;
        },
    }
    Ok(sqlx::query_as::<_,TivInspection>(&format!("{TIV_SELECT} WHERE i.id=$1")).bind(inspection_id).fetch_one(&mut **tx).await?)
}

async fn update_equipment_tiv_condition(tx:&mut sqlx::Transaction<'_,sqlx::Postgres>,id:Uuid,status_after_tiv:&str)->Result<(),AppError>{
    let (old_condition,status):(String,String)=sqlx::query_as("SELECT condition_status,status FROM equipment WHERE id=$1 FOR UPDATE").bind(id).fetch_one(&mut **tx).await?;
    let Some(new_condition)=condition_after_tiv(status_after_tiv).filter(|condition|*condition!=old_condition.as_str()) else { return Ok(()); };
    sqlx::query("UPDATE equipment SET condition_status=$1,updated_at=now() WHERE id=$2").bind(new_condition).bind(id).execute(&mut **tx).await?;
    let from_state=serde_json::json!({"condition_status":&old_condition,"status":&status});
    let to_state=serde_json::json!({"condition_status":new_condition,"status":&status});
    sqlx::query("INSERT INTO equipment_events(equipment_id,event_type,from_state,to_state,comment) VALUES($1,'maintenance_reported',$2,$3,'État set to needs repair after NOK Contrôle TIV')").bind(id).bind(from_state).bind(to_state).execute(&mut **tx).await?;
    Ok(())
}

fn validate_tiv_status(status:&str)->Result<(),AppError>{
    if !["OK","NOK","À réviser"].contains(&status){return Err(AppError::BadRequest("status_after_tiv must be OK, NOK or À réviser".into()))}
    Ok(())
}
fn validate_tiv_details(i:&NewTivInspection,family:TivFamily)->Result<(),AppError>{
    let has_regulator_fields=i.val_mp_bar.is_some()||i.gauge_pressure_indication.is_some()
        ||i.second_stage_hose_first_stage.is_some()||i.second_stage_hose_second_stage.is_some()
        ||i.ds_hose_first_stage.is_some()||i.ds_hose_ds.is_some()
        ||i.octopus_hose_first_stage.is_some()||i.octopus_hose_octopus.is_some()
        ||i.gauge_hose_first_stage.is_some()||i.gauge_hose_gauge.is_some();
    let has_cylinder_fields=i.ffessm_database_ok.is_some()||i.tiv_technician.is_some()
        ||i.post_tiv_status.is_some()||i.external_repairs.is_some()||i.internal_repairs.is_some();
    let has_stab_fields=i.octo_hook.is_some()||i.functional_dumps.is_some()
        ||i.fen_stop_functional.is_some()||i.marking_ok.is_some()
        ||i.general_condition.is_some()||i.holds_pressure_30min.is_some();
    let fields_match=match family {
        TivFamily::Generic=>!has_regulator_fields&&!has_cylinder_fields&&!has_stab_fields,
        TivFamily::Regulator=>!has_cylinder_fields&&!has_stab_fields,
        TivFamily::Cylinder=>!has_regulator_fields&&!has_stab_fields,
        TivFamily::Stab=>!has_regulator_fields&&!has_cylinder_fields,
    };
    if !fields_match {
        return Err(AppError::BadRequest("TIV details do not match the equipment category".into()));
    }
    if i.post_tiv_status.as_deref().is_some_and(|status|!["OK","À requalifier"].contains(&status)){
        return Err(AppError::BadRequest("post_tiv_status must be OK or À requalifier".into()));
    }
    if i.general_condition.as_deref().is_some_and(|condition|!["Usée","Moyenne","Bonne","Neuve"].contains(&condition)){
        return Err(AppError::BadRequest("Invalid stab general_condition".into()));
    }
    Ok(())
}
fn tiv_status_allows_availability(status:Option<&str>,post_tiv_status:Option<&str>)->bool{
    status.map_or(true,|value|value=="OK")
        && post_tiv_status.map_or(true,|value|value=="OK")
}
fn condition_after_tiv(status:&str)->Option<&'static str>{
    (status=="NOK").then_some("needs_repair")
}

pub async fn change_condition(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    Json(i): Json<ÉtatRequest>,
) -> Result<Json<Equipment>, AppError> {
    check_comment(&i.comment)?;
    if !["ready", "needs_repair"].contains(&i.condition_status.as_str()) {
        return Err(AppError::BadRequest(
            "condition_status must be ready or needs_repair".into(),
        ));
    }

    let mut tx = s.db.begin().await?;
    let old: Option<(String, String)> = sqlx::query_as(
        "SELECT condition_status,status FROM equipment WHERE id=$1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let (old_condition, old_status) = old.ok_or(AppError::NotFound)?;
    let on_loan: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM loans WHERE equipment_id=$1 AND returned_at IS NULL)",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    if on_loan {
        return Err(AppError::Conflict(
            "Equipment is currently checked out".into(),
        ));
    }

    let event_type = if i.condition_status == "ready" {
        "condition_marked_ready"
    } else {
        "maintenance_reported"
    };
    sqlx::query("UPDATE equipment SET condition_status=$1,updated_at=now() WHERE id=$2")
        .bind(&i.condition_status).bind(id).execute(&mut *tx).await?;
    let from_state=serde_json::json!({"condition_status":&old_condition,"status":&old_status});
    let to_state=serde_json::json!({"condition_status":&i.condition_status,"status":&old_status});
    sqlx::query(
        "INSERT INTO equipment_events(equipment_id,event_type,from_state,to_state,comment) \
         VALUES($1,$2,$3,$4,$5)",
    )
    .bind(id)
    .bind(event_type)
    .bind(from_state)
    .bind(to_state)
    .bind(i.comment.trim())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(Json(
        sqlx::query_as::<_, Equipment>(&format!("{EQ_SELECT} WHERE e.id=$1"))
            .bind(id)
            .fetch_one(&s.db)
            .await?,
    ))
}
fn canonical_diving_level(value: &str) -> Option<&'static str> {
    LEVELS.iter().copied().find(|level| level.eq_ignore_ascii_case(value.trim()))
}

fn normalized_value(value: &str) -> String {
    value
        .nfkd()
        .filter(|character| !is_combining_mark(*character))
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn canonical_apnea_level(value: &str) -> Option<&'static str> {
    let normalized = normalized_value(value);
    APNEA_LEVELS
        .iter()
        .copied()
        .find(|level| normalized_value(level) == normalized)
}

fn normalized_member_name(value: &str) -> String {
    normalized_value(value)
}

#[derive(Debug)]
struct ImportedMember {
    full_name: String,
    diving_level: Option<String>,
    apnea_level: Option<String>,
}

#[derive(Debug, Default)]
struct ParsedMemberWorkbook {
    members: Vec<ImportedMember>,
    skipped: usize,
    unknown_diving_levels: usize,
    unknown_apnea_levels: usize,
}

#[derive(Debug, Serialize)]
pub struct MemberImportSummary {
    imported: usize,
    duplicates: usize,
    skipped: usize,
    updated: usize,
    unknown_diving_levels: usize,
    unknown_apnea_levels: usize,
}

#[derive(Debug, FromRow)]
struct ImportExistingMember {
    id: Uuid,
    full_name: String,
    diving_level: Option<String>,
    apnea_level: Option<String>,
}

fn parse_member_workbook(bytes: &[u8]) -> Result<ParsedMemberWorkbook, AppError> {
    let mut workbook = open_workbook_auto_from_rs(Cursor::new(bytes))
        .map_err(|error| AppError::BadRequest(format!("Cannot read spreadsheet: {error}")))?;
    let range = workbook
        .worksheet_range_at(0)
        .ok_or_else(|| AppError::BadRequest("Spreadsheet has no worksheets".into()))?
        .map_err(|error| AppError::BadRequest(format!("Cannot read worksheet: {error}")))?;
    let headers: Vec<String> = range
        .rows()
        .next()
        .ok_or_else(|| AppError::BadRequest("Spreadsheet is empty".into()))?
        .iter()
        .map(|cell| normalized_value(cell.to_string().trim_start_matches('\u{feff}')))
        .collect();
    let required_headers = [
        "nom adhérent",
        "prénom adhérent",
        "niveau ffessm plongée",
        "niveau ffessm d'apnée",
    ];
    let columns: Vec<usize> = required_headers
        .iter()
        .map(|header| {
            let header = normalized_value(header);
            headers.iter().position(|value| value == &header)
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| {
            AppError::BadRequest(format!(
                "Spreadsheet is missing one or more required columns: {}",
                required_headers.join(", ")
            ))
        })?;

    let mut parsed = ParsedMemberWorkbook::default();
    for row in range.rows().skip(1) {
        let value_at = |column: usize| {
            row.get(column)
                .map(ToString::to_string)
                .unwrap_or_default()
                .trim()
                .to_owned()
        };
        let last_name = value_at(columns[0]);
        let first_name = value_at(columns[1]);
        let diving_raw = value_at(columns[2]);
        let apnea_raw = value_at(columns[3]);
        if last_name.is_empty() && first_name.is_empty() {
            continue;
        }
        if last_name.is_empty() || first_name.is_empty() {
            parsed.skipped += 1;
            continue;
        }

        let diving_level = canonical_diving_level(&diving_raw).map(str::to_owned);
        let apnea_level = canonical_apnea_level(&apnea_raw).map(str::to_owned);
        if !diving_raw.is_empty() && diving_level.is_none() {
            parsed.unknown_diving_levels += 1;
        }
        if !apnea_raw.is_empty() && apnea_level.is_none() {
            parsed.unknown_apnea_levels += 1;
        }
        parsed.members.push(ImportedMember {
            full_name: format!("{first_name} {last_name}"),
            diving_level,
            apnea_level,
        });
    }
    Ok(parsed)
}

pub async fn import_members(
    State(s): State<AppState>,
    mut multipart: Multipart,
) -> Result<Json<MemberImportSummary>, AppError> {
    let mut uploaded_file = None;
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|error| AppError::BadRequest(format!("Invalid upload: {error}")))?
    {
        if field.name() != Some("file") {
            continue;
        }
        if uploaded_file.is_some() {
            return Err(AppError::BadRequest(
                "Upload exactly one spreadsheet file".into(),
            ));
        }
        let bytes = field
            .bytes()
            .await
            .map_err(|error| AppError::BadRequest(format!("Cannot read uploaded file: {error}")))?;
        if bytes.len() > MAX_MEMBER_IMPORT_BYTES {
            return Err(AppError::BadRequest(
                "Spreadsheet must be 10 MB or smaller".into(),
            ));
        }
        uploaded_file = Some(bytes.to_vec());
    }
    let bytes = uploaded_file
        .ok_or_else(|| AppError::BadRequest("Choose a spreadsheet file to import".into()))?;
    let ParsedMemberWorkbook {
        members,
        skipped,
        unknown_diving_levels,
        unknown_apnea_levels,
    } = parse_member_workbook(&bytes)?;

    let mut tx = s.db.begin().await?;
    let existing = sqlx::query_as::<_, ImportExistingMember>(
        "SELECT id, full_name, diving_level, apnea_level FROM members",
    )
    .fetch_all(&mut *tx)
    .await?;
    let mut by_name = HashMap::new();
    for member in existing {
        by_name
            .entry(normalized_member_name(&member.full_name))
            .or_insert(member);
    }

    let mut summary = MemberImportSummary {
        imported: 0,
        duplicates: 0,
        skipped,
        updated: 0,
        unknown_diving_levels,
        unknown_apnea_levels,
    };
    for member in members {
        let key = normalized_member_name(&member.full_name);
        if let Some(existing) = by_name.get_mut(&key) {
            summary.duplicates += 1;
            let diving_level = if existing.diving_level.is_none() {
                member.diving_level.as_deref()
            } else {
                None
            };
            let apnea_level = if existing.apnea_level.is_none() {
                member.apnea_level.as_deref()
            } else {
                None
            };
            if diving_level.is_some() || apnea_level.is_some() {
                sqlx::query(
                    "UPDATE members SET \
                        diving_level = COALESCE(diving_level, $2), \
                        apnea_level = COALESCE(apnea_level, $3) \
                     WHERE id = $1",
                )
                .bind(existing.id)
                .bind(diving_level)
                .bind(apnea_level)
                .execute(&mut *tx)
                .await?;
                if let Some(level) = diving_level {
                    existing.diving_level = Some(level.to_owned());
                }
                if let Some(level) = apnea_level {
                    existing.apnea_level = Some(level.to_owned());
                }
                summary.updated += 1;
            }
        } else {
            let inserted = sqlx::query_as::<_, ImportExistingMember>(
                "INSERT INTO members(full_name, diving_level, apnea_level) \
                 VALUES($1, $2, $3) \
                 RETURNING id, full_name, diving_level, apnea_level",
            )
            .bind(&member.full_name)
            .bind(&member.diving_level)
            .bind(&member.apnea_level)
            .fetch_one(&mut *tx)
            .await?;
            by_name.insert(key, inserted);
            summary.imported += 1;
        }
    }
    tx.commit().await?;
    Ok(Json(summary))
}

pub async fn list_members(State(s):State<AppState>)->Result<Json<Vec<Member>>,AppError>{Ok(Json(sqlx::query_as::<_,Member>("SELECT id,full_name,diving_level,apnea_level,active,material,tiv_qualified,created_at FROM members ORDER BY full_name").fetch_all(&s.db).await?))}
pub async fn create_member(State(s):State<AppState>,Json(i):Json<NewMember>)->Result<(StatusCode,Json<Member>),AppError>{
    i.validate().map_err(|e|AppError::BadRequest(e.to_string()))?;
    let diving_level=if i.diving_level.trim().is_empty(){None}else{Some(canonical_diving_level(&i.diving_level).ok_or_else(||AppError::BadRequest("Invalid diving_level".into()))?)};
    let apnea_level=match i.apnea_level.as_deref().map(str::trim).filter(|v|!v.is_empty()){Some(v)=>Some(canonical_apnea_level(v).ok_or_else(||AppError::BadRequest("Invalid apnea_level".into()))?),None=>None};
    let row=sqlx::query_as::<_,Member>("INSERT INTO members(full_name,diving_level,apnea_level,material,tiv_qualified) VALUES($1,$2,$3,$4,$5) RETURNING id,full_name,diving_level,apnea_level,active,material,tiv_qualified,created_at")
        .bind(i.full_name.trim()).bind(diving_level).bind(apnea_level).bind(i.material).bind(i.tiv_qualified).fetch_one(&s.db).await?;
    Ok((StatusCode::CREATED,Json(row)))
}
pub async fn update_member(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    Json(i): Json<UpdateMember>,
) -> Result<Json<Member>, AppError> {
    let name_clean = match i.full_name.as_deref() {
        Some(raw) => {
            let t = raw.trim();
            if t.is_empty() || t.len() > 160 {
                return Err(AppError::BadRequest(
                    "full_name must be 1-160 characters".into(),
                ));
            }
            Some(t)
        }
        None => None,
    };
    let diving_level = match i.diving_level.as_deref() {
        Some(level) if level.trim().is_empty() => Some(""),
        Some(level) => Some(canonical_diving_level(level).ok_or_else(|| AppError::BadRequest("Invalid diving_level".into()))?),
        None => None,
    };
    let apnea_level = match i.apnea_level.as_deref() {
        Some(level) if level.trim().is_empty() => Some(""),
        Some(level) => Some(canonical_apnea_level(level).ok_or_else(|| AppError::BadRequest("Invalid apnea_level".into()))?),
        None => None,
    };

    Ok(Json(
        sqlx::query_as::<_, Member>(
            "UPDATE members SET \
                full_name   = COALESCE($1, full_name), \
                diving_level = CASE WHEN $2 IS NULL THEN diving_level WHEN $2 = '' THEN NULL ELSE $2 END, \
                active      = COALESCE($3, active), \
                material = COALESCE($4, material), \
                tiv_qualified = COALESCE($5, tiv_qualified), \
                apnea_level = CASE WHEN $6 IS NULL THEN apnea_level WHEN $6 = '' THEN NULL ELSE $6 END \
             WHERE id=$7 \
             RETURNING id, full_name, diving_level, apnea_level, active, material, tiv_qualified, created_at",
        )
        .bind(name_clean)
        .bind(diving_level)
        .bind(i.active)
        .bind(i.material)
        .bind(i.tiv_qualified)
        .bind(apnea_level)
        .bind(id)
        .fetch_optional(&s.db)
        .await?
        .ok_or(AppError::NotFound)?,
    ))
}
pub async fn list_loans(State(s):State<AppState>)->Result<Json<Vec<Loan>>,AppError>{Ok(Json(sqlx::query_as::<_,Loan>(&format!("{LOAN_SELECT} ORDER BY l.checked_out_at DESC")).fetch_all(&s.db).await?))}
pub async fn checkout(
    State(s): State<AppState>,
    Json(i): Json<CheckoutRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), AppError> {
    let mut ids = i.equipment_ids.unwrap_or_default();
    if let Some(id) = i.equipment_id {
        ids.push(id);
    }
    ids.sort();
    ids.dedup();
    if ids.is_empty() {
        return Err(AppError::BadRequest("Select at least one equipment item".into()));
    }
    if ids.len() > 50 {
        return Err(AppError::BadRequest("A checkout can contain at most 50 items".into()));
    }
    let comment = i.comment.as_deref().or(i.notes.as_deref()).unwrap_or("Equipment checked out");
    check_comment(comment)?;
    let mut tx = s.db.begin().await?;
    let active: Option<bool> = sqlx::query_scalar("SELECT active FROM members WHERE id=$1")
        .bind(i.member_id)
        .fetch_optional(&mut *tx)
        .await?;
    if active != Some(true) {
        return Err(AppError::BadRequest("Member does not exist or is inactive".into()));
    }
    let group = Uuid::new_v4();
    let mut ids_created = Vec::new();
    for equipment_id in ids {
        let state: Option<(String, String, Option<String>, Option<String>)> = sqlx::query_as(
            "SELECT e.status,e.condition_status, \
             (SELECT t.status_after_tiv FROM equipment_tiv_inspections t WHERE t.equipment_id=e.id \
                ORDER BY t.inspection_date DESC,t.created_at DESC,t.id DESC LIMIT 1), \
             (SELECT c.post_tiv_status FROM equipment_tiv_inspections t \
                LEFT JOIN equipment_tiv_cylinder_details c ON c.inspection_id=t.id \
                WHERE t.equipment_id=e.id ORDER BY t.inspection_date DESC,t.created_at DESC,t.id DESC LIMIT 1) \
             FROM equipment e WHERE e.id=$1 FOR UPDATE",
        )
        .bind(equipment_id)
        .fetch_optional(&mut *tx)
        .await?;
        let (borrow_status, condition, tiv_status, post_tiv_status) =
            state.ok_or(AppError::NotFound)?;
        if borrow_status != "available" {
            return Err(AppError::Conflict(format!(
                "Equipment {equipment_id} is not available"
            )));
        }
        if condition != "ready" {
            return Err(AppError::Conflict(format!(
                "Equipment {equipment_id} needs repair and cannot be borrowed"
            )));
        }
        if !tiv_status_allows_availability(tiv_status.as_deref(), post_tiv_status.as_deref()) {
            return Err(AppError::Conflict(format!(
                "Equipment {equipment_id} is not borrowable: its latest TIV status requires attention"
            )));
        }
        let loan_id: Uuid = sqlx::query_scalar(
            "INSERT INTO loans(loan_group_id,equipment_id,member_id,due_at,notes) \
             VALUES($1,$2,$3,$4,$5) RETURNING id",
        )
        .bind(group)
        .bind(equipment_id)
        .bind(i.member_id)
        .bind(i.due_at)
        .bind(i.notes.as_deref())
        .fetch_one(&mut *tx)
        .await?;
        sqlx::query("UPDATE equipment SET status='checked_out',updated_at=now() WHERE id=$1")
            .bind(equipment_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "INSERT INTO equipment_events(equipment_id,loan_id,event_type,from_state,to_state,comment) \
             VALUES($1,$2,'checked_out',jsonb_build_object('status','available'), \
                    jsonb_build_object('status','checked_out','member_id',$3),$4)",
        )
        .bind(equipment_id)
        .bind(loan_id)
        .bind(i.member_id)
        .bind(comment.trim())
        .execute(&mut *tx)
        .await?;
        ids_created.push(loan_id);
    }
    tx.commit().await?;
    let mut result = Vec::new();
    for loan_id in ids_created {
        result.push(
            sqlx::query_as::<_, Loan>(&format!("{LOAN_SELECT} WHERE l.id=$1"))
                .bind(loan_id)
                .fetch_one(&s.db)
                .await?,
        );
    }
    Ok((
        StatusCode::CREATED,
        Json(serde_json::json!({"loan_group_id":group,"loans":result})),
    ))
}
pub async fn return_equipment(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    body: Option<Json<ReturnRequest>>,
) -> Result<Json<Loan>, AppError> {
    let request = body.map(|Json(value)| value).unwrap_or_default();
    let comment = request
        .comment
        .as_deref()
        .unwrap_or("Equipment returned");
    check_comment(comment)?;
    if let Some(condition) = &request.condition_status {
        if !["ready", "needs_repair"].contains(&condition.as_str()) {
            return Err(AppError::BadRequest(
                "condition_status must be ready or needs_repair".into(),
            ));
        }
    }

    let mut tx = s.db.begin().await?;
    let row: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT l.equipment_id,e.condition_status FROM loans l \
         JOIN equipment e ON e.id=l.equipment_id \
         WHERE l.id=$1 AND l.returned_at IS NULL FOR UPDATE OF l,e",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let (equipment_id, old_condition) = row.ok_or(AppError::NotFound)?;
    let new_condition = request
        .condition_status
        .as_deref()
        .unwrap_or(&old_condition);
    let next_status = "available";

    sqlx::query("UPDATE loans SET returned_at=now() WHERE id=$1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "UPDATE equipment SET status=$1,condition_status=$2,characteristic_date=CURRENT_DATE,updated_at=now() \
         WHERE id=$3",
    )
    .bind(next_status)
    .bind(new_condition)
    .bind(equipment_id)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO equipment_events(equipment_id,loan_id,event_type,from_state,to_state,comment) \
         VALUES($1,$2,'returned',jsonb_build_object('status','checked_out','condition_status',$3), \
                jsonb_build_object('status',$4,'condition_status',$5),$6)",
    )
    .bind(equipment_id)
    .bind(id)
    .bind(&old_condition)
    .bind(next_status)
    .bind(new_condition)
    .bind(comment.trim())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(Json(
        sqlx::query_as::<_, Loan>(&format!("{LOAN_SELECT} WHERE l.id=$1"))
            .bind(id)
            .fetch_one(&s.db)
            .await?,
    ))
}

pub async fn update_equipment(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    Json(i): Json<UpdateEquipment>,
) -> Result<Json<Equipment>, AppError> {
    i.validate().map_err(|e| AppError::BadRequest(e.to_string()))?;
    if let Some(connection) = i.regulator_connection.as_deref() {
        if !["DIN", "ETRIER"].contains(&connection) {
            return Err(AppError::BadRequest(
                "regulator_connection must be DIN or ETRIER".into(),
            ));
        }
    }
    let comment = i.comment.as_deref().unwrap_or("Equipment details updated");
    check_comment(comment)?;
    let attributes = if i.attributes.is_object() { i.attributes.clone() } else { serde_json::json!({}) };

    let mut tx = s.db.begin().await?;

    // Snapshot old values for the audit event (and to 404 cleanly).
    let old: Option<(String, Option<Uuid>, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>, serde_json::Value, Option<Uuid>, Option<chrono::NaiveDate>)> =
        sqlx::query_as(
            "SELECT name, category_id, brand, regulator_connection, size, description, serial_number, attributes, responsible_member_id, characteristic_date \
             FROM equipment WHERE id=$1 FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
    let (old_name, old_cat, old_brand, old_conn, old_size, old_desc, old_serial, old_attributes, old_responsible, old_characteristic_date) =
        old.ok_or(AppError::NotFound)?;

    sqlx::query(
        "UPDATE equipment SET name=$1, category_id=$2, brand=$3, regulator_connection=$4, \
                            size=$5, description=$6, serial_number=$7, attributes=$8, responsible_member_id=$9, characteristic_date=$10, updated_at=now() \
         WHERE id=$11",
    )
    .bind(i.name.trim())
    .bind(i.category_id)
    .bind(i.brand.as_deref().map(str::trim).filter(|v| !v.is_empty()))
    .bind(i.regulator_connection.as_deref())
    .bind(i.size.as_deref().map(str::trim).filter(|v| !v.is_empty()))
    .bind(i.description.as_deref())        // <-- was i.description
    .bind(i.serial_number.as_deref())      // <-- was i.serial_number
    .bind(&attributes).bind(i.responsible_member_id).bind(i.characteristic_date)
    .bind(id)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO equipment_events(equipment_id,event_type,from_state,to_state,comment) \
         VALUES($1,'note', \
                jsonb_build_object('name',$2,'category_id',$3,'brand',$4, \
                                   'regulator_connection',$5,'size',$6,'description',$7, \
                                   'serial_number',$8,'attributes',$9,'responsible_member_id',$10,'characteristic_date',$11), \
                jsonb_build_object('name',$12,'category_id',$13,'brand',$14, \
                                   'regulator_connection',$15,'size',$16,'description',$17, \
                                   'serial_number',$18,'attributes',$19,'responsible_member_id',$20,'characteristic_date',$21), \
                $22)",
    )
    .bind(id)
    .bind(&old_name).bind(old_cat).bind(&old_brand).bind(&old_conn)
    .bind(&old_size).bind(&old_desc).bind(&old_serial).bind(&old_attributes).bind(old_responsible).bind(old_characteristic_date)
    .bind(i.name.trim()).bind(i.category_id)
    .bind(i.brand.as_deref().map(str::trim).filter(|v| !v.is_empty()))
    .bind(i.regulator_connection.as_deref())
    .bind(i.size.as_deref().map(str::trim).filter(|v| !v.is_empty()))
    .bind(i.description.as_deref())        // <-- was i.description
    .bind(i.serial_number.as_deref())      // <-- was i.serial_number
    .bind(&attributes).bind(i.responsible_member_id).bind(i.characteristic_date)
    .bind(comment.trim())
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    Ok(Json(
        sqlx::query_as::<_, Equipment>(&format!("{EQ_SELECT} WHERE e.id=$1"))
            .bind(id)
            .fetch_one(&s.db)
            .await?,
    ))
}



pub async fn start_equipment_revision(State(s):State<AppState>,Path(id):Path<Uuid>,Json(i):Json<RevisionRequest>)->Result<Json<Equipment>,AppError>{
    check_comment(&i.comment)?;
    let mut tx=s.db.begin().await?;
    let state:Option<(String,String,Option<String>,Option<String>)>=sqlx::query_as("SELECT e.status,e.condition_status,(SELECT t.status_after_tiv FROM equipment_tiv_inspections t WHERE t.equipment_id=e.id ORDER BY t.inspection_date DESC,t.created_at DESC,t.id DESC LIMIT 1),(SELECT c.post_tiv_status FROM equipment_tiv_inspections t LEFT JOIN equipment_tiv_cylinder_details c ON c.inspection_id=t.id WHERE t.equipment_id=e.id ORDER BY t.inspection_date DESC,t.created_at DESC,t.id DESC LIMIT 1) FROM equipment e WHERE e.id=$1 FOR UPDATE").bind(id).fetch_optional(&mut *tx).await?;
    let (old_status,condition,tiv_status,post_tiv_status)=state.ok_or(AppError::NotFound)?;
    if old_status=="checked_out" || sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM loans WHERE equipment_id=$1 AND returned_at IS NULL)").bind(id).fetch_one(&mut *tx).await? {
        return Err(AppError::Conflict("Retour de this equipment before starting revision".into()));
    }
    if old_status=="in_revision" { return Err(AppError::Conflict("Equipment is already in revision".into())); }
    sqlx::query("UPDATE equipment SET status='in_revision',updated_at=now() WHERE id=$1").bind(id).execute(&mut *tx).await?;
    let from_state=serde_json::json!({"status":&old_status,"condition_status":&condition,"tiv_status":&tiv_status,"post_tiv_status":&post_tiv_status});
    let to_state=serde_json::json!({"status":"in_revision","condition_status":&condition,"tiv_status":&tiv_status,"post_tiv_status":&post_tiv_status});
    sqlx::query("INSERT INTO equipment_events(equipment_id,event_type,from_state,to_state,comment) VALUES($1,'revision_started',$2,$3,$4)").bind(id).bind(from_state).bind(to_state).bind(i.comment.trim()).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(sqlx::query_as::<_,Equipment>(&format!("{EQ_SELECT} WHERE e.id=$1")).bind(id).fetch_one(&s.db).await?))
}

pub async fn complete_equipment_revision(State(s):State<AppState>,Path(id):Path<Uuid>,Json(i):Json<RevisionRequest>)->Result<Json<Equipment>,AppError>{
    check_comment(&i.comment)?;
    let mut tx=s.db.begin().await?;
    let state:Option<(String,String)>=sqlx::query_as("SELECT status,condition_status FROM equipment WHERE id=$1 FOR UPDATE").bind(id).fetch_optional(&mut *tx).await?;
    let (old_status,old_condition)=state.ok_or(AppError::NotFound)?;
    if old_status!="in_revision" { return Err(AppError::Conflict("Equipment must be in revision before revision can be completed".into())); }
    if sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM loans WHERE equipment_id=$1 AND returned_at IS NULL)").bind(id).fetch_one(&mut *tx).await? {
        return Err(AppError::Conflict("Equipment with an open loan cannot complete revision".into()));
    }
    let latest:Option<(Uuid,NaiveDate,String,Option<String>)>=sqlx::query_as("SELECT i.id,i.inspection_date,i.status_after_tiv,c.post_tiv_status FROM equipment_tiv_inspections i LEFT JOIN equipment_tiv_cylinder_details c ON c.inspection_id=i.id WHERE i.equipment_id=$1 ORDER BY i.inspection_date DESC,i.created_at DESC,i.id DESC LIMIT 1 FOR UPDATE OF i").bind(id).fetch_optional(&mut *tx).await?;
    let (old_tiv_id,new_tiv_id,old_tiv_status,old_post_tiv_status,new_tiv_status,new_post_tiv_status)=match latest {
        Some((tiv_id,inspection_date,status,post_status))=>{
            let needs_status_change=status!="OK"||post_status.as_deref()==Some("À requalifier");
            let new_id=if needs_status_change {
                let mut changes=Vec::new();
                if status!="OK" {
                    changes.push(format!("TIV status changed from {status} to OK."));
                }
                if let Some(post_status)=post_status.as_deref().filter(|value|*value!="OK") {
                    changes.push(format!("Bottle status changed from {post_status} to OK."));
                }
                let change_description=changes.join(" ");
                let comments=format!("{change_description} {}",i.comment.trim());
                let new_id=sqlx::query_scalar::<_,Uuid>("INSERT INTO equipment_tiv_inspections(equipment_id,inspection_date,comments,status_after_tiv,entry_type) VALUES($1,GREATEST(CURRENT_DATE,$2),$3,'OK','status_change') RETURNING id")
                    .bind(id).bind(inspection_date).bind(comments).fetch_one(&mut *tx).await?;
                if post_status.is_some() {
                    sqlx::query("INSERT INTO equipment_tiv_cylinder_details(inspection_id,post_tiv_status) VALUES($1,'OK')")
                        .bind(new_id).execute(&mut *tx).await?;
                }
                Some(new_id)
            } else {
                Some(tiv_id)
            };
            let resulting_tiv_status=if needs_status_change {Some("OK".to_string())} else {Some(status.clone())};
            let resulting_post_status=if needs_status_change {
                post_status.as_ref().map(|_|"OK".to_string())
            } else {
                post_status.clone()
            };
            (Some(tiv_id),new_id,Some(status),post_status,resulting_tiv_status,resulting_post_status)
        },
        None=>(None,None,None,None,None,None),
    };
    sqlx::query("UPDATE equipment SET status='available',condition_status='ready',updated_at=now() WHERE id=$1").bind(id).execute(&mut *tx).await?;
    let from_state=serde_json::json!({"status":old_status,"condition_status":old_condition,"tiv_status":old_tiv_status,"post_tiv_status":old_post_tiv_status,"tiv_inspection_id":old_tiv_id});
    let to_state=serde_json::json!({"status":"available","condition_status":"ready","tiv_status":new_tiv_status,"post_tiv_status":new_post_tiv_status,"tiv_inspection_id":new_tiv_id});
    sqlx::query("INSERT INTO equipment_events(equipment_id,event_type,from_state,to_state,comment) VALUES($1,'revision_completed',$2,$3,$4)").bind(id).bind(from_state).bind(to_state).bind(i.comment.trim()).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(sqlx::query_as::<_,Equipment>(&format!("{EQ_SELECT} WHERE e.id=$1")).bind(id).fetch_one(&s.db).await?))
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct CategoryAttributeDefinition { pub id: Option<Uuid>, pub field_key: String, pub label: String, pub field_type: String, #[serde(default = "empty_json_array")] pub options: serde_json::Value, #[serde(default)] pub required: bool, #[serde(default)] pub position: i32 }

fn empty_json_array() -> serde_json::Value { serde_json::Value::Array(Vec::new()) }

pub async fn list_category_attributes(State(s):State<AppState>, Path(category_id):Path<Uuid>) -> Result<Json<Vec<CategoryAttributeDefinition>>,AppError> {
    let rows = sqlx::query_as::<_, (Uuid,String,String,String,serde_json::Value,bool,i32)>("SELECT id,field_key,label,field_type,options,required,position FROM category_attribute_definitions WHERE category_id=$1 ORDER BY position,label")
        .bind(category_id).fetch_all(&s.db).await?;
    Ok(Json(rows.into_iter().map(|(id,field_key,label,field_type,options,required,position)| CategoryAttributeDefinition { id:Some(id),field_key,label,field_type,options,required,position }).collect()))
}

pub async fn replace_category_attributes(State(s):State<AppState>, Path(category_id):Path<Uuid>, Json(fields):Json<Vec<CategoryAttributeDefinition>>) -> Result<Json<Vec<CategoryAttributeDefinition>>,AppError> {
    if fields.len()>100 { return Err(AppError::BadRequest("At most 100 fields per category".into())); }
    let exists:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM equipment_categories WHERE id=$1)").bind(category_id).fetch_one(&s.db).await?;
    if !exists { return Err(AppError::NotFound); }
    let mut tx=s.db.begin().await?;
    sqlx::query("DELETE FROM category_attribute_definitions WHERE category_id=$1").bind(category_id).execute(&mut *tx).await?;
    for (idx,f) in fields.iter().enumerate() {
        let key=f.field_key.trim(); let label=f.label.trim();
        if key.is_empty() || label.is_empty() || key.len()>80 || label.len()>120 || !["text","number","date","boolean","select","textarea"].contains(&f.field_type.as_str()) { return Err(AppError::BadRequest("Invalid category field definition".into())); }
        sqlx::query("INSERT INTO category_attribute_definitions(category_id,field_key,label,field_type,options,required,position) VALUES($1,$2,$3,$4,$5,$6,$7)")
            .bind(category_id).bind(key).bind(label).bind(&f.field_type).bind(&f.options).bind(f.required).bind(if f.position==0 {idx as i32} else {f.position}).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    list_category_attributes(State(s),Path(category_id)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowed_levels_are_fixed() {
        assert_eq!(LEVELS.len(), 12);
        assert!(!LEVELS.contains(&"N5"));
    }

    #[test]
    fn member_spreadsheet_maps_supported_levels_and_leaves_unknown_levels_blank() {
        let mut workbook = rust_xlsxwriter::Workbook::new();
        let sheet = workbook.add_worksheet();
        for (column, header) in [
            "Nom adhérent",
            "Prénom adhérent",
            "Niveau FFESSM Plongée",
            "Niveau FFESSM d'apnée",
            "Autres qualifications de plongée/apnée",
        ]
        .iter()
        .enumerate()
        {
            sheet.write_string(0, column as u16, *header).unwrap();
        }
        for (column, value) in [
            "Dupont",
            "Élodie",
            "N2",
            "Apnéiste (Indoor Freediver 1*)",
            "ignored",
        ]
        .iter()
        .enumerate()
        {
            sheet.write_string(1, column as u16, *value).unwrap();
        }
        for (column, value) in ["Martin", "Paul", "N5", "Unknown", "ignored"]
            .iter()
            .enumerate()
        {
            sheet.write_string(2, column as u16, *value).unwrap();
        }

        let bytes = workbook.save_to_buffer().unwrap();
        let parsed = parse_member_workbook(&bytes).unwrap();
        assert_eq!(parsed.members.len(), 2);
        assert_eq!(parsed.members[0].full_name, "Élodie Dupont");
        assert_eq!(parsed.members[0].diving_level.as_deref(), Some("N2"));
        assert_eq!(
            parsed.members[0].apnea_level.as_deref(),
            Some("Apnéiste (Indoor Freediver 1*)")
        );
        assert_eq!(parsed.members[1].diving_level, None);
        assert_eq!(parsed.members[1].apnea_level, None);
        assert_eq!(parsed.unknown_diving_levels, 1);
        assert_eq!(parsed.unknown_apnea_levels, 1);
    }

    #[test]
    fn imported_member_names_normalize_case_and_whitespace() {
        assert_eq!(
            normalized_member_name("  Élodie   Dupont "),
            normalized_member_name("elodie dupont")
        );
    }

    #[test]
    fn qr_prefix_is_stable() {
        assert_eq!(format!("DCM:{}", Uuid::nil()), "DCM:00000000-0000-0000-0000-000000000000");
    }

    #[test]
    fn tiv_status_controls_availability() {
        assert!(tiv_status_allows_availability(None, None));
        assert!(tiv_status_allows_availability(Some("OK"), Some("OK")));
        assert!(!tiv_status_allows_availability(Some("NOK"), None));
        assert!(!tiv_status_allows_availability(Some("À réviser"), None));
        assert!(!tiv_status_allows_availability(Some("OK"), Some("À requalifier")));
    }

    #[test]
    fn failed_tiv_requires_repair_condition() {
        assert_eq!(condition_after_tiv("NOK"), Some("needs_repair"));
        assert_eq!(condition_after_tiv("À réviser"), None);
        assert_eq!(condition_after_tiv("OK"), None);
    }

    #[test]
    fn checkout_due_date_is_date_only() {
        let request: CheckoutRequest = serde_json::from_value(serde_json::json!({
            "member_id": Uuid::nil(),
            "due_at": "2025-01-15"
        }))
        .unwrap();
        assert_eq!(request.due_at, Some(NaiveDate::from_ymd_opt(2025, 1, 15).unwrap()));
    }

    #[test]
    fn tiv_status_values_are_validated() {
        assert!(validate_tiv_status("OK").is_ok());
        assert!(validate_tiv_status("NOK").is_ok());
        assert!(validate_tiv_status("À réviser").is_ok());
        assert!(validate_tiv_status("Unknown").is_err());
    }

    #[test]
    fn equipment_category_names_map_to_inventory_classes() {
        assert_eq!(equipment_class(Some("Détendeur")), EquipmentClass::Regulator);
        assert_eq!(equipment_class(Some("Stab")), EquipmentClass::Stab);
        assert_eq!(equipment_class(Some("Bouteille")), EquipmentClass::Cylinder);
        assert_eq!(equipment_class(Some("Mask")), EquipmentClass::Other);
        assert_eq!(equipment_class(None), EquipmentClass::Other);
    }

    #[test]
    fn tiv_categories_choose_their_detail_family() {
        assert_eq!(tiv_family(Some("Détendeur")), TivFamily::Regulator);
        assert_eq!(tiv_family(Some("Bouteille")), TivFamily::Cylinder);
        assert_eq!(tiv_family(Some("Stab")), TivFamily::Stab);
        assert_eq!(tiv_family(Some("Mask")), TivFamily::Generic);
        assert_eq!(tiv_family(None), TivFamily::Generic);
    }

    #[test]
    fn tiv_details_must_match_the_equipment_family() {
        let inspection: NewTivInspection = serde_json::from_value(serde_json::json!({
            "inspection_date": "2025-01-01",
            "status_after_tiv": "OK",
            "val_mp_bar": 9.5
        })).unwrap();
        assert!(validate_tiv_details(&inspection, TivFamily::Regulator).is_ok());
        assert!(validate_tiv_details(&inspection, TivFamily::Generic).is_err());
    }
}
