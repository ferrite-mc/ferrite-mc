//! Prometheus text exposition formatter for [`crate::TickMonitor`].

use std::fmt::Write as _;

use crate::TickMonitor;

/// Renders global TPS and MSPT gauges from `monitor` in Prometheus text exposition format.
pub fn render_metrics(monitor: &TickMonitor) -> String {
    let tps = monitor.tps();
    let mspt = monitor.mspt();
    let mut out = String::with_capacity(768);
    let _ = writeln!(out, "# HELP ferrite_tps Server ticks per second by window.");
    let _ = writeln!(out, "# TYPE ferrite_tps gauge");
    let _ = writeln!(out, "ferrite_tps{{window=\"5s\"}} {:.3}", tps.last_5s);
    let _ = writeln!(out, "ferrite_tps{{window=\"1m\"}} {:.3}", tps.last_1m);
    let _ = writeln!(out, "ferrite_tps{{window=\"5m\"}} {:.3}", tps.last_5m);
    let _ = writeln!(out, "ferrite_tps{{window=\"15m\"}} {:.3}", tps.last_15m);

    let _ = writeln!(
        out,
        "# HELP ferrite_mspt_10s Milliseconds per tick over the last 10s."
    );
    let _ = writeln!(out, "# TYPE ferrite_mspt_10s gauge");
    let _ = writeln!(
        out,
        "ferrite_mspt_10s{{stat=\"avg\"}} {:.3}",
        mspt.last_10s.avg
    );
    let _ = writeln!(
        out,
        "ferrite_mspt_10s{{stat=\"p50\"}} {:.3}",
        mspt.last_10s.p50
    );
    let _ = writeln!(
        out,
        "ferrite_mspt_10s{{stat=\"p95\"}} {:.3}",
        mspt.last_10s.p95
    );
    let _ = writeln!(
        out,
        "ferrite_mspt_10s{{stat=\"p99\"}} {:.3}",
        mspt.last_10s.p99
    );
    let _ = writeln!(
        out,
        "ferrite_mspt_10s{{stat=\"max\"}} {:.3}",
        mspt.last_10s.max
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn renders_valid_prometheus_gauges() {
        let monitor = TickMonitor::with_regions(2);
        monitor.record(0, Duration::from_millis(25));
        let text = render_metrics(&monitor);
        assert!(text.contains("ferrite_tps{window=\"1m\"}"));
        assert!(text.contains("ferrite_mspt_10s{stat=\"p95\"}"));
    }
}
