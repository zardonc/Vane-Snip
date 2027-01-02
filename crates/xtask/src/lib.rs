const ALLOWED: &[&str] = &[
    "MIT",
    "Apache-2.0",
    "BSD-1-Clause",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "ISC",
    "Zlib",
    "BSL-1.0",
    "CC0-1.0",
    "CC-BY-4.0",
    "Unicode-3.0",
    "Unicode-DFS-2016",
    "OFL-1.1",
    "Unlicense",
    "0BSD",
    "CDLA-Permissive-2.0",
    "MPL-2.0",
];

pub fn permitted_license(expression: &str) -> bool {
    let mode = spdx::ParseMode {
        allow_slash_as_or_operator: true,
        ..spdx::ParseMode::STRICT
    };
    let Ok(parsed) = spdx::Expression::parse_mode(expression, mode) else {
        return false;
    };
    parsed.evaluate(|requirement| {
        let license = requirement.license.id().map(|id| id.name);
        match requirement.addition.as_ref() {
            None => license.is_some_and(|name| ALLOWED.contains(&name)),
            Some(addition) => {
                license == Some("Apache-2.0")
                    && addition.id().is_some_and(|id| id.name == "LLVM-exception")
            }
        }
    })
}
