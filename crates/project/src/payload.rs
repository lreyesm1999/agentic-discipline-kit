//! What `init` installs, embedded by the build script.

include!(concat!(env!("OUT_DIR"), "/payload.rs"));

/// The names that start with `prefix`, in order.
pub fn names(prefix: &str) -> impl Iterator<Item = &'static str> + '_ {
    FILES
        .iter()
        .map(|(name, _)| *name)
        .filter(move |name| name.starts_with(prefix))
}

/// The bytes of one file.
pub fn bytes(name: &str) -> &'static [u8] {
    let found = FILES.iter().find(|(known, _)| *known == name);
    found.map_or_else(
        || panic!("{name} is not in the payload"),
        |(_, bytes)| bytes,
    )
}

/// One file as text.
pub fn text(name: &str) -> &'static str {
    std::str::from_utf8(bytes(name)).unwrap_or_else(|_| panic!("{name} is not UTF-8"))
}
