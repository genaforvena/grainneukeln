//! Seam 4 gate: on all 25 rhythm-hallucination fixtures every grain start is an entry of the
//! committed `beat_grid_floor_ms` grid (the oracle's golden, H6). Grains never start off the grid,
//! in either regime (locked to a pulse, or the invented 500 ms grid).

use gk_grains::plan_rw;

const GOLDEN: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/reference/hallucination/hallucination_golden.json"
);

#[test]
fn every_grain_start_is_a_grid_entry_on_all_fixtures() {
    let text = std::fs::read_to_string(GOLDEN).expect("hallucination golden is committed");
    let v: serde_json::Value = serde_json::from_str(&text).expect("golden is JSON");
    let fixtures = v["fixtures"].as_array().expect("fixtures array");
    assert_eq!(fixtures.len(), 25, "the golden holds 25 fixtures");
    let mut checked = 0usize;
    for f in fixtures {
        let name = f["name"].as_str().unwrap();
        let grid: Vec<i64> = f["beat_grid_floor_ms"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_i64().unwrap())
            .collect();
        for divider in [1usize, 2, 4, 8] {
            for seed in 0u64..3 {
                let plan = plan_rw(&grid, divider, 120.0, seed, None);
                if grid.is_empty() {
                    assert!(
                        plan.grains.is_empty(),
                        "{name}: empty grid must give no grains"
                    );
                    continue;
                }
                assert!(
                    !plan.grains.is_empty(),
                    "{name}: non-empty grid gave no grains"
                );
                for g in &plan.grains {
                    assert!(
                        grid.contains(&g.start_ms),
                        "{name} divider {divider} seed {seed}: start {} is off the grid",
                        g.start_ms
                    );
                }
                checked += plan.grains.len();
            }
        }
    }
    assert!(checked > 0);
}
