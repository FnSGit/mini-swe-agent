//! Built-in YAML configs embedded at compile time, so the lifted binary does not read the
//! Python source tree at run time.

pub const FILES: &[(&str, &str)] = &[
    (
        "default.yaml",
        include_str!("../../assets/config/default.yaml"),
    ),
    ("mini.yaml", include_str!("../../assets/config/mini.yaml")),
    (
        "mini_textbased.yaml",
        include_str!("../../assets/config/mini_textbased.yaml"),
    ),
    (
        "benchmarks/programbench.yaml",
        include_str!("../../assets/config/benchmarks/programbench.yaml"),
    ),
    (
        "benchmarks/swebench.yaml",
        include_str!("../../assets/config/benchmarks/swebench.yaml"),
    ),
    (
        "benchmarks/swebench_backticks.yaml",
        include_str!("../../assets/config/benchmarks/swebench_backticks.yaml"),
    ),
    (
        "benchmarks/swebench_modal.yaml",
        include_str!("../../assets/config/benchmarks/swebench_modal.yaml"),
    ),
    (
        "benchmarks/swebench_xml.yaml",
        include_str!("../../assets/config/benchmarks/swebench_xml.yaml"),
    ),
];

pub fn find(relative: &str) -> Option<&'static str> {
    FILES
        .iter()
        .find(|(name, _)| *name == relative)
        .map(|(_, text)| *text)
}
