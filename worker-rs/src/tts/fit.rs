//! `voice_fit`: one voice made of all the recordings of a person. Each is heard in stretches as long as the one a cloned `tts` would
//! enroll; the speaker embedding of the voice is the mean of those that agree, and the reference codes come from one of them.

use super::clone::{self, py_path, Crop, Enroller, Io, Trace, MAX_RECORDINGS};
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
/// another person would be, or far less like them than they are like each other, is left out. Who the person is says the one most like all
/// the others: only what sounds like that one can count, so that two people are rarely blended, however many recordings each has. Measured with
/// pairs of real people: 0 to 14 % of the voices, as some sound as much alike as one person does; of five people 40 to 52 %. Of two that
/// differ the first one stays.
fn centre(all: &[Vec<f32>]) -> (Vec<f32>, Vec<bool>) {
    let mean = |used: &[bool]| {
        let mut sum = vec![0.0f32; all[0].len()];
        for (v, _) in all.iter().zip(used).filter(|(_, used)| **used) {
            sum.iter_mut().zip(v).for_each(|(s, x)| *s += x);
        }
        unit(&sum)
    };
    let like: Vec<Option<Vec<f32>>> = all.iter().map(|a| Some(all.iter().map(|b| dot(a, b)).collect())).collect();
    let lead = clone::middle(&like, |_| true).expect("there is one at least");
    let near: Vec<bool> =
        all.iter().enumerate().map(|(i, v)| i == lead || dot(v, &all[lead]) >= clone::SAME_PERSON).collect();
    let mut used = near.clone();
    // Each round judges by a mean without what the last one left out; it settles in two or three.
    for _ in 0..if near.iter().filter(|near| **near).count() > 2 { 4 } else { 0 } {
        let middle = mean(&used);
        let like: Vec<f32> = all.iter().map(|v| dot(v, &middle)).collect();
        let inside = |f: &dyn Fn(f32) -> f32| {
            median(like.iter().zip(&used).filter(|(_, used)| **used).map(|(s, _)| f(*s)).collect())
        };
        let typical = inside(&|s| s);
        let spread = inside(&|s| (s - typical).abs()).max(0.01);
        let least = clone::SAME_PERSON.max(typical - 3.0 * 1.4826 * spread);
        let now: Vec<bool> = like.iter().zip(&near).map(|(s, near)| *near && *s >= least).collect();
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

/// What the stretches of one recording give to the voice, each with the length of its embedding, or why they give nothing. Only what is the
/// recording's own fault leaves it out; any other error would come with every recording and ends the job.
fn listen(
    recording: usize,
    crops: &[Crop],
    clean: impl Fn(&Crop) -> Result<Vec<f32>>,
    embedding: impl Fn(&[f32]) -> Result<Vec<f32>>,
    step: impl Fn(usize),
) -> Result<(Vec<(Part, f32)>, Option<&'static str>)> {
    let (mut parts, mut why) = (Vec::new(), Some("unreadable"));
    for (j, crop) in crops.iter().enumerate() {
        step(j);
        let sound = match clean(crop) {
            Ok(sound) => sound,
            Err(e) if crop.is_to_blame(&e) => continue,
            Err(e) => return Err(e),
        };
        // Silence has an embedding of its own, and would pull the voice towards it.
        if sound.iter().all(|v| v.abs() < 1e-3) {
            why = why.and(Some("silent"));
            continue;
        }
        let emb = match embedding(&sound) {
            Ok(emb) => emb,
            Err(e) if crop.is_to_blame(&e) => continue,
            Err(e) => return Err(e),
        };
        let rank = match crop.problem() {
            None => 0,
            Some("quiet") => 1,
            _ => 2,
        };
        why = None;
        parts.push((Part { recording, emb: unit(&emb), clean: sound, rank }, norm(&emb)));
    }
    Ok((parts, why))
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
        let count = crops.len();
        let (heard, why) = listen(
            i,
            &crops,
            |crop| enroller.clean(&io, crop, &trace),
            |clean| enroller.embedding(&io, clean, &trace),
            |j| {
                progress(
                    0.05 + 0.9 * (i as f64 + j as f64 / count as f64) / all.len() as f64,
                    "Listening to the recordings",
                )
            },
        )?;
        for (part, length) in heard {
            parts.push(part);
            lengths.push(length);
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

    #[test]
    fn only_the_recordings_own_fault_leaves_it_out() {
        let (crops, sound) = ([Crop::of(vec![0.3; 48_000]), Crop::of(vec![0.3; 48_000])], vec![0.3f32; 4]);
        let short = || WorkerError::new("WORKER_ERROR", "The cleaned reference is too short for the denoiser.");
        let full = || WorkerError::py("OSError", "no space left");
        let emb = |_: &[f32]| Ok(vec![3.0, 4.0]);
        let (parts, why) = listen(7, &crops, |_| Ok(sound.clone()), emb, |_| ()).unwrap();
        assert_eq!((parts.len(), parts[0].0.recording, parts[0].1, why), (2, 7, 5.0, None));
        let (parts, why) = listen(0, &crops, |_| Err(short()), emb, |_| ()).unwrap();
        assert_eq!((parts.len(), why), (0, Some("unreadable")));
        let (parts, why) = listen(0, &crops, |_| Ok(vec![0.0; 4]), emb, |_| ()).unwrap();
        assert_eq!((parts.len(), why), (0, Some("silent")));
        assert!(listen(0, &crops, |_| Err(full()), emb, |_| ()).is_err_and(|e| e.message.contains("no space")));
        assert!(listen(0, &crops, |_| Ok(sound.clone()), |_| Err(full()), |_| ())
            .is_err_and(|e| e.message.contains("no space")));
    }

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
    fn people_who_do_not_sound_alike_are_not_blended_however_many_recordings_each_has() {
        // recordings of a person 30 degrees around them (0.75 to each other), the people a right angle apart or more
        let of = |who: usize, take: usize| {
            let mut v = vec![0.0; 16];
            v[who] = 30f32.to_radians().cos();
            v[5 + take] = 30f32.to_radians().sin();
            v
        };
        for (people, kept) in [
            (vec![1, 1], 1),
            (vec![2, 1], 2),
            (vec![2, 2], 2),
            (vec![5, 5], 5),
            (vec![6, 4], 6),
            (vec![7, 3], 7),
            (vec![1, 1, 1, 1, 1], 1),
        ] {
            let list: Vec<(usize, Vec<f32>)> = people
                .iter()
                .enumerate()
                .flat_map(|(who, n)| (0..*n).map(move |i| (who, i)))
                .enumerate()
                .map(|(at, (who, _))| (who, of(who, at)))
                .collect();
            for first in 0..list.len() {
                let mut turned = list.clone();
                turned.rotate_left(first);
                let (_, used) = centre(&turned.iter().map(|(_, v)| v.clone()).collect::<Vec<_>>());
                let mut who: Vec<usize> =
                    turned.iter().zip(&used).filter(|(_, used)| **used).map(|((who, _), _)| *who).collect();
                assert_eq!(who.len(), kept, "{people:?} from {first}");
                who.dedup();
                assert_eq!(who.len(), 1, "{people:?} from {first}");
                assert!(people.iter().all(|n| *n == kept) || who == [0], "the larger part of {people:?}");
            }
        }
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
