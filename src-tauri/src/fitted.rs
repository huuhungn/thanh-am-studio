//! The voice made from every recording of a person (the `voice_fit` job), as it is kept in the voice's own record:
//! `fitted: {from: [asset ids], data: hex, recordings: [{id, used, why}]}`. `from` are the recordings it comes from, `recordings` all that were looked at, `data` is the worker's kept enrolment, sealed with the model pack it
//! was made with. An older version ignores the field and reads from `reference_asset_id`.

use crate::store::recordings;
use serde_json::{json,Value};
use sha2::{Digest,Sha256};
use std::{fs,path::{Path,PathBuf}};

/// A made voice is 16 KB at most: 192 numbers and 125 frames of 16 codes.
const MOST:usize=32*1024;

fn bytes(fitted:&Value)->Option<Vec<u8>>{
 let hex=fitted["data"].as_str().filter(|h|h.is_ascii()&&h.len()%2==0&&(72..=2*MOST).contains(&h.len()))?;
 (0..hex.len()).step_by(2).map(|i|u8::from_str_radix(&hex[i..i+2],16).ok()).collect()
}
/// What a voice keeps of the file `made` and of what the worker says of each recording it was given.
pub fn record(made:&Path,recordings:&Value)->Result<Value,String>{
 let rows=recordings.as_array().filter(|r|r.iter().all(|r|r["id"].is_string())).ok_or("INVALID_OUTPUT: recordings")?;
 let from:Vec<&Value>=rows.iter().filter(|r|r["used"]==true).map(|r|&r["id"]).collect();
 let fitted=json!({"from":from,"data":fs::read(made).map_err(|e|e.to_string())?.iter().map(|x|format!("{x:02x}")).collect::<String>(),"recordings":rows});
 bytes(&fitted).map(|_|fitted).ok_or_else(||"INVALID_OUTPUT: the made voice has a wrong size".into())
}
/// Whether the voice still has every recording its made voice comes from: one that was taken out may have been somebody else.
pub fn belongs(voice:&Value)->bool{let has=recordings(voice);voice["fitted"]["from"].as_array().is_some_and(|f|!f.is_empty()&&f.iter().all(|a|a.as_str().is_some_and(|a|has.iter().any(|h|h==a))))}
/// Whether the made voice comes from a look at every recording the voice has.
pub fn whole(voice:&Value)->bool{belongs(voice)&&recordings(voice).iter().all(|a|voice["fitted"]["recordings"].as_array().is_some_and(|rows|rows.iter().any(|r|r["id"]==a.as_str())))}
/// Whether the made voice is undamaged and of this model pack.
pub fn sealed(pack:&Path,voice:&Value)->bool{
 let Some(b)=bytes(&voice["fitted"]) else{return false};let Some((seal,body))=b.split_at_checked(32) else{return false};
 fs::read(pack.join("installed.json")).is_ok_and(|p|Sha256::new().chain_update(p).chain_update(body).finalize()[..]==*seal)
}
/// What a cloned voice reads with, in few letters: the start of its made voice, or the recording itself. `voiceState` in domain.ts says the same
/// of the voice as it is now.
pub fn state(voice:&Value,made:bool)->Option<String>{if made{voice["fitted"]["data"].as_str().and_then(|d|d.get(..16))}else{voice["reference_asset_id"].as_str()}.map(str::to_string)}
/// The file name of the made voice in `samples`, by what is in it.
pub fn file_name(voice:&Value)->Option<String>{if !belongs(voice){return None}bytes(&voice["fitted"]).map(|b|format!("{:x}.fitted.voice",Sha256::digest(b)))}
/// The made voice as the file the worker reads (`voice_cache`), written when it is not there; nothing when the voice has none, or one of another
/// model pack or damaged, which the worker would replace by what it makes of the first recording.
pub fn file(samples:&Path,pack:&Path,voice:&Value)->Option<PathBuf>{
 let path=samples.join(file_name(voice)?);let b=bytes(&voice["fitted"])?;if !sealed(pack,voice){return None}
 if fs::read(&path).is_ok_and(|there|there==b){return Some(path)}
 fs::create_dir_all(samples).ok()?;let part=samples.join(format!("{}.part",uuid::Uuid::new_v4()));
 let kept=fs::write(&part,&b).is_ok()&&(fs::rename(&part,&path).is_ok()||path.is_file());let _=fs::remove_file(&part);
 kept.then_some(path)
}
