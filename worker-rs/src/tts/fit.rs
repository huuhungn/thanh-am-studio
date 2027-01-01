//! `voice_fit`: one voice made of all the recordings of a person. Every recording is enrolled as a cloned `tts` would enroll it; the
//! speaker embedding of the voice is the mean of those that agree, and the reference codes come from one of them.

use super::clone::{self, py_path, Enroller, Io, Trace, MAX_RECORDINGS};
use crate::error::{Result, WorkerError};
use crate::paths::contained_path;
use ortffi::{Env, SessionOptions};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

/// What was made of one recording.
struct Part {
    emb: Vec<f32>,
    codes: Vec<i64>,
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
    let (mut parts, mut whys) = (Vec::new(), Vec::new());
    for (i, (_, recording)) in all.iter().enumerate() {
        progress(0.05 + 0.9 * i as f64 / all.len() as f64, "Listening to the recordings");
        let part = enroller.clean(&io, &io.crop(&py_path(recording), &trace), &trace).and_then(|clean| {
            // Silence has an embedding of its own, and would pull the voice towards it.
            if clean.iter().all(|v| v.abs() < 1e-3) {
                return Ok(None);
            }
            Ok(Some(Part {
                emb: enroller.embedding(&io, &clean, &trace)?,
                codes: enroller.codes(&io, &clean, &trace)?,
            }))
        });
        whys.push(match &part {
            Ok(Some(_)) => None,
            Ok(None) => Some("silent"),
            Err(_) => Some("unreadable"),
        });
        if let Ok(Some(part)) = part {
            parts.push((i, part));
        }
    }
    if parts.is_empty() {
        return Err(WorkerError::new("INVALID_AUDIO", "No recording of this voice can be read."));
    }
    let units: Vec<Vec<f32>> = parts.iter().map(|(_, p)| unit(&p.emb)).collect();
    let (middle, used) = centre(&units);
    for ((i, _), _) in parts.iter().zip(&used).filter(|(_, used)| !**used) {
        whys[*i] = Some("other");
    }
    let kept: Vec<usize> = (0..parts.len()).filter(|&i| used[i]).collect();
    let best = kept.iter().copied().max_by(|&a, &b| dot(&units[a], &middle).total_cmp(&dot(&units[b], &middle)));
    let best = &parts[best.expect("the centre keeps one")].1;
    let length = median(kept.iter().map(|&i| norm(&parts[i].1.emb)).collect());
    let emb: Vec<f32> = middle.iter().map(|x| x * length).collect();
    clone::remember(&path, &model_dir, &emb, &best.codes).map_err(|e| WorkerError::py("OSError", e))?;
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
    fn the_median_of_an_even_count_is_between_the_two_in_the_middle() {
        assert_eq!(median(vec![3.0, 1.0, 2.0]), 2.0);
        assert_eq!(median(vec![4.0, 1.0, 2.0, 3.0]), 2.5);
        assert_eq!(median(Vec::new()), 0.0);
    }
}
