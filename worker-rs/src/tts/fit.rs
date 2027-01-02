//! `voice_fit`: one voice made of all the recordings of a person. Each is heard in stretches as long as the one a cloned `tts` would
//! enroll; the speaker embedding of the voice is the mean of those that agree, and the reference codes come from one of them.

use super::clone::{self, py_path, Enroller, Io, Trace, MAX_RECORDINGS};
use crate::error::{Result, WorkerError};
use crate::paths::contained_path;
use ortffi::{Env, SessionOptions};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

/// The stretches of sound a voice is made of at most, all recordings together: one long recording counts as many short ones.
/// Measured: 30 and 50 read no more like the person than 20.
const MOST: usize = 20;

/// What was made of one stretch of a recording.
struct Part {
    recording: usize,
    emb: Vec<f32>,
    /// The sound without noise, from which the codes are made should it lead.
    clean: Vec<f32>,
    /// Where it stands in the choice of the one that leads: without a problem first, then those that are only quiet.
    rank: u8,
}

fn norm(v: &[f32]) -> f32 {
    v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-9)
}

fn unit(v: &[f32]) -> Vec<f32> {
    let n = norm(v);
    v.iter().map(|x| x / n).collect()
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn median(mut v: Vec<f32>) -> f32 {
    v.sort_by(f32::total_cmp);
    let n = v.len();
    if n == 0 {
        0.0
    } else {
        (v[(n - 1) / 2] + v[n / 2]) / 2.0
    }
}

/// The direction the unit vectors `all` point to together, and which of them it is the mean of: one that is no more like the rest than
/// another person would be, or far less like them than they are like each other, is left out. Of two that differ the first one stays.
fn centre(all: &[Vec<f32>]) -> (Vec<f32>, Vec<bool>) {
    let mean = |used: &[bool]| {
        let mut sum = vec![0.0f32; all[0].len()];
        for (v, _) in all.iter().zip(used).filter(|(_, used)| **used) {
            sum.iter_mut().zip(v).for_each(|(s, x)| *s += x);
        }
        unit(&sum)
    };
    let mut used = vec![true; all.len()];
    if all.len() == 2 {
        used[1] = dot(&all[0], &all[1]) >= clone::SAME_PERSON;
    }
    // Each round judges by a mean without what the last one left out; it settles in two or three.
    for _ in 0..if all.len() > 2 { 4 } else { 0 } {
        let middle = mean(&used);
        let like: Vec<f32> = all.iter().map(|v| dot(v, &middle)).collect();
        let inside = |f: &dyn Fn(f32) -> f32| {
            median(like.iter().zip(&used).filter(|(_, used)| **used).map(|(s, _)| f(*s)).collect())
        };
        let typical = inside(&|s| s);
        let spread = inside(&|s| (s - typical).abs()).max(0.01);
        let least = clone::SAME_PERSON.max(typical - 3.0 * 1.4826 * spread);
        let now: Vec<bool> = like.iter().map(|s| *s >= least).collect();
        if now == used || !now.contains(&true) {
            break;
        }
        used = now;
    }
    (mean(&used), used)
}

/// The `centre` of the person the recordings are of, and the parts it is the mean of. Who that is, each recording says with one voice, so that a
/// long one of somebody else does not outvote the others; then every part counts.
fn person(parts: &[Part]) -> (Vec<f32>, Vec<bool>) {
    let mut each: Vec<(usize, Vec<f32>)> = Vec::new();
    for part in parts {
        match each.last_mut() {
            Some((i, sum)) if *i == part.recording => sum.iter_mut().zip(&part.emb).for_each(|(s, x)| *s += x),
            _ => each.push((part.recording, part.emb.clone())),
        }
    }
    let (_, same) = centre(&each.iter().map(|(_, sum)| unit(sum)).collect::<Vec<_>>());
    let of_them = |p: &Part| each.iter().zip(&same).any(|((i, _), same)| *i == p.recording && *same);
    let (middle, near) = centre(&parts.iter().filter(|p| of_them(p)).map(|p| p.emb.clone()).collect::<Vec<_>>());
    let mut near = near.into_iter();
    (middle, parts.iter().map(|p| of_them(p) && near.next() == Some(true)).collect())
}

/// `voice_fit(payload, output_dir, progress)`: `{"path", "recordings": [{"id", "used", "why"}]}`, `why` a recording is left out being
/// `unreadable`, `silent` or `other` (not like the rest). The file is a kept enrollment (`clone::remember`) a `tts` reads as `voice_cache`.
pub fn voice_fit(
    payload: &Map<String, Value>,
    output_dir: &Path,
    progress: &dyn Fn(f64, &str),
    site_packages: &Path,
) -> Result<Value> {
    let model_dir = PathBuf::from(payload.get("model_path").and_then(Value::as_str).unwrap_or_default());
    crate::download::verify_model(&model_dir, Some("vieneu-v3"))?;
    let listed = payload.get("recordings").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let all: Vec<(&str, &str)> = listed.iter().filter_map(|r| r["id"].as_str().zip(r["path"].as_str())).collect();
    if all.len() != listed.len() || !(1..=MAX_RECORDINGS).contains(&all.len()) {
        return Err(WorkerError::new("INVALID_REQUEST", "recordings must list 1..20 recordings."));
    }
    let name = payload.get("output_name").and_then(Value::as_str).unwrap_or_default();
    let path = contained_path(output_dir, name)?;
    let io = Io::load(site_packages, None)?;
    let env = Env::load(&crate::health::ort_dll_path(), "vang-clone")?;
    let enroller = Enroller::load(&env, &SessionOptions::new(&env)?, &model_dir)?;
    let trace = Trace::from_env();
    let mut lengths = Vec::new();
    let (mut parts, mut whys): (Vec<Part>, Vec<Option<&str>>) = (Vec::new(), Vec::new());
    for (i, (_, recording)) in all.iter().enumerate() {
        let crops = io.crops(&py_path(recording), (MOST / all.len()).max(1), &trace);
        let (count, mut why) = (crops.len(), Some("unreadable"));
        for (j, crop) in crops.iter().enumerate() {
            let at = (i as f64 + j as f64 / count as f64) / all.len() as f64;
            progress(0.05 + 0.9 * at, "Listening to the recordings");
            let Ok(clean) = enroller.clean(&io, crop, &trace) else { continue };
            // Silence has an embedding of its own, and would pull the voice towards it.
            if clean.iter().all(|v| v.abs() < 1e-3) {
                why = why.and(Some("silent"));
                continue;
            }
            let Ok(emb) = enroller.embedding(&io, &clean, &trace) else { continue };
            let rank = match crop.problem() {
                None => 0,
                Some("quiet") => 1,
                _ => 2,
            };
            why = None;
            parts.push(Part { recording: i, emb: unit(&emb), clean, rank });
            lengths.push(norm(&emb));
        }
        whys.push(why);
    }
    if parts.is_empty() {
        return Err(WorkerError::new("INVALID_AUDIO", "No recording of this voice can be read."));
    }
    let (middle, used) = person(&parts);
    for (i, why) in whys.iter_mut().enumerate().filter(|(_, why)| why.is_none()) {
        if !parts.iter().zip(&used).any(|(p, used)| p.recording == i && *used) {
            *why = Some("other");
        }
    }
    let kept: Vec<usize> = (0..parts.len()).filter(|&i| used[i]).collect();
    let nearer = |a: &Part, b: &Part| b.rank.cmp(&a.rank).then(dot(&a.emb, &middle).total_cmp(&dot(&b.emb, &middle)));
    let best = kept.iter().map(|&i| &parts[i]).max_by(|a, b| nearer(a, b)).expect("the centre keeps one");
    let codes = enroller.codes(&io, &best.clean, &trace)?;
    let length = median(kept.iter().map(|&i| lengths[i]).collect());
    let emb: Vec<f32> = middle.iter().map(|x| x * length).collect();
    clone::remember(&path, &model_dir, &emb, &codes).map_err(|e| WorkerError::py("OSError", e))?;
    let recordings: Vec<Value> =
        all.iter().zip(&whys).map(|((id, _), why)| json!({"id": id, "used": why.is_none(), "why": why})).collect();
    Ok(json!({"path": path.to_string_lossy(), "recordings": recordings}))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A unit vector `degrees` away from the first axis, in the plane of the first and the `axis`-th.
    fn at(degrees: f32, axis: usize) -> Vec<f32> {
        let mut v = vec![0.0; 8];
        v[0] = degrees.to_radians().cos();
        v[axis] = degrees.to_radians().sin();
        v
    }

    #[test]
    fn the_centre_leaves_out_who_is_not_like_the_rest() {
        let person: Vec<Vec<f32>> = (1..7).map(|axis| at(25.0, axis)).collect();
        let (middle, used) = centre(&person);
        assert_eq!(used, [true; 6]);
        // Any one of them is 25 degrees off: 0.91.
        assert!(dot(&middle, &at(0.0, 1)) > 0.98, "the mean is nearer to the person than any one recording");
        // somebody else, wherever they are in the list
        for place in 0..7 {
            let mut mixed = person.clone();
            mixed.insert(place, at(95.0, 7));
            let (clean, used) = centre(&mixed);
            assert_eq!(used.iter().position(|u| !u), Some(place));
            assert_eq!(used.iter().filter(|u| **u).count(), 6);
            assert!(dot(&clean, &middle) > 0.999_99, "they leave no trace");
        }
        // one recording is the voice itself; of two that differ the first one is
        for (list, kept) in [(vec![at(25.0, 1)], vec![true]), (vec![at(25.0, 1), at(105.0, 1)], vec![true, false])] {
            let (alone, used) = centre(&list);
            assert_eq!(used, kept);
            assert!(dot(&alone, &list[0]) > 0.999_99);
        }
        assert_eq!(centre(&person[..2]).1, [true, true]);
    }

    #[test]
    fn a_long_recording_of_somebody_else_does_not_outvote_the_others() {
        let part = |recording, emb| Part { recording, emb, clean: Vec::new(), rank: 0 };
        let mut parts: Vec<Part> = (1..4).map(|i| part(i, at(25.0, i))).collect();
        // ten stretches of a stranger first, and one of the person in which a door slams
        parts.splice(0..0, (0..10).map(|_| part(0, at(100.0, 7))));
        parts.extend([part(4, at(25.0, 4)), part(4, at(85.0, 5)), part(4, at(25.0, 6))]);
        let (middle, used) = person(&parts);
        let expected: Vec<bool> = (0..16).map(|i| i >= 10 && i != 14).collect();
        assert_eq!(used, expected);
        assert!(dot(&middle, &at(0.0, 1)) > 0.97);
    }

    #[test]
    fn the_median_of_an_even_count_is_between_the_two_in_the_middle() {
        assert_eq!(median(vec![3.0, 1.0, 2.0]), 2.0);
        assert_eq!(median(vec![4.0, 1.0, 2.0, 3.0]), 2.5);
        assert_eq!(median(Vec::new()), 0.0);
    }
}
