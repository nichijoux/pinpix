use std::time::Duration;

/// Thirty observations, with median, nearest-rank P95 and maximum in ns.
pub fn report(name: &str, round: usize, times: &mut [Duration]) {
    assert_eq!(times.len(), 30);
    times.sort_unstable();
    let median = (times[14].as_nanos() + times[15].as_nanos()) / 2;
    println!(
        "LATENCY,{name},{round},30,{median},{},{}",
        times[28].as_nanos(),
        times[29].as_nanos()
    );
}
