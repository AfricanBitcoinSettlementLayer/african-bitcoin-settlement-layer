//! A pool record saved by `abslctl check-pool --record` during a stage three
//! daemon run (run against the stand-in Bitcoin nodes): three blocks signed
//! by the key holders, an appeal drawn to five outside judges, the judging
//! log pinned by the key holders, a refund. Replayed with no service.

use std::collections::BTreeMap;

use abslctl::check::{Source, check_pool};
use serde_json::Value;

const RECORD: &str = include_str!("fixtures/stage_three_judging_record.json");

struct Saved {
    pool_id: [u8; 32],
    sequencer_key: [u8; 32],
    responses: BTreeMap<String, (u16, Value)>,
}

impl Source for Saved {
    fn get(&self, path: &str) -> Result<(u16, Value), String> {
        Ok(self
            .responses
            .get(path)
            .cloned()
            .unwrap_or((404, Value::Null)))
    }
}

fn fixed(text: &str) -> [u8; 32] {
    let bytes: Vec<u8> = (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
        .collect();
    bytes.try_into().unwrap()
}

fn load() -> Saved {
    let saved: Value = serde_json::from_str(RECORD).unwrap();
    Saved {
        pool_id: fixed(saved["pool_id"].as_str().unwrap()),
        sequencer_key: fixed(saved["sequencer_key"].as_str().unwrap()),
        responses: saved["responses"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(path, answer)| {
                (
                    path.clone(),
                    (
                        u16::try_from(answer[0].as_u64().unwrap()).unwrap(),
                        answer[1].clone(),
                    ),
                )
            })
            .collect(),
    }
}

fn first_log_page(saved: &mut Saved) -> &mut Value {
    let path = saved
        .responses
        .keys()
        .find(|path| path.ends_with("/judging/log?from=1"))
        .unwrap()
        .clone();
    &mut saved.responses.get_mut(&path).unwrap().1
}

#[test]
fn the_saved_record_passes_with_its_judging_log() {
    let saved = load();
    let report = check_pool(&saved, saved.pool_id, saved.sequencer_key).unwrap();
    assert!(
        report
            .checked
            .iter()
            .any(|line| line.starts_with("judging log:"))
    );
}

#[test]
fn a_judging_log_entry_taken_out_is_refused() {
    let mut saved = load();
    first_log_page(&mut saved)["entries"]
        .as_array_mut()
        .unwrap()
        .remove(3);
    assert!(check_pool(&saved, saved.pool_id, saved.sequencer_key).is_err());
}

#[test]
fn a_judging_log_entry_changed_is_refused() {
    let mut saved = load();
    let entry = &mut first_log_page(&mut saved)["entries"][2]["entry_hex"];
    let text = entry.as_str().unwrap().to_owned();
    let at = text.len() - 10;
    let flipped = if &text[at..=at] == "0" { "1" } else { "0" };
    *entry = Value::String(format!("{}{flipped}{}", &text[..at], &text[at + 1..]));
    assert!(check_pool(&saved, saved.pool_id, saved.sequencer_key).is_err());
}
