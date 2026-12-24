//! What the repository scan sees, and the code graph that follows it.

use crate::common::{Builder, Scratch, oracle, setting};
use crate::differential::run;
use adk_assurance_plane::discovery::scan;
use adk_assurance_plane::symbols::python_symbols;
use serde_json::{Value, json};

fn write(s: &mut Builder, path: &str, text: &str) {
    s.step(json!({"do": "write", "path": path, "text": text}));
}

fn call(s: &mut Builder, name: &str, arguments: Value) -> usize {
    s.step(json!({"do": "call", "name": name, "arguments": arguments, "local": false}))
}

const DECLARATIONS: &str = r#"
import os, sys as system
from . import sibling
from ..above.it import (a, b)

@decorate(lambda define: "class def")
# a comment about def
@again
async def outer(x: int = 1) -> None:
    from inside import thing
    class Inner:
        def method(self): ...
        def method(self): ...
        if True:
            @staticmethod
            def method(): pass
        elif x:
            def chosen(): pass
        else:
            class Inner: pass
    try:
        def tried(): pass
    except ValueError:
        import handled
    else:
        def otherwise(): pass
    finally:
        def last(): pass

for i in range(3):
    def looped(): pass
else:
    def done(): pass
with open("x") as f, g:
    def opened(): pass
match x:
    case [1, *_] if y:
        def matched(): pass
    case _:
        class Fallback(Base, metaclass=M): pass
while True:
    def \
        broken_line(): pass
@one
class ñandú: pass
def ﬁeld(): return f"{x!r:>{width}}" 'class No: pass'
type Alias[T] = list[T]
def generic[T: int](x: T) -> T: ...
"#;

#[test]
fn files_are_read_within_bounds() {
    let mut s = Builder::default();
    write(&mut s, "declares.py", DECLARATIONS);
    write(
        &mut s,
        "dos.py",
        "def one():\r\n    pass\r\rclass Two: pass\r\n",
    );
    write(&mut s, "bom.py", "\u{feff}def marked(): pass\n");
    write(&mut s, "invalid.py", "def broken(:\n");
    write(&mut s, "indented.py", "def f():\n\tpass\n        pass\n");
    write(&mut s, "null.py", "x = 1\0\n");
    write(
        &mut s,
        "form.py",
        "\u{c}def fed(): pass\n\u{c}\nclass After: pass\n",
    );
    write(&mut s, "secret.md", "api_key = \"abcdefghijklmnop1234\"\n");
    write(&mut s, "long.txt", &"é1\r\n".repeat(3_000));
    write(&mut s, "limit.txt", &"x".repeat(262_144));
    write(&mut s, "large.py", &"x".repeat(262_145));
    write(&mut s, "sum.py", &format!("x = 1{}\n", " + 1".repeat(900)));
    write(&mut s, "a-b/x.md", "one\n");
    write(&mut s, "a/x.md", "two\n");
    write(&mut s, "B/x.md", "three\n");
    write(&mut s, "db/1.sql", "select 1;\n");
    write(&mut s, ".github/workflows/ci.yml", "on: push\n");
    write(&mut s, "AGENTS.md", "rules\n");
    // Ecosystems: the shallowest folder wins, ignored and deep folders do not count.
    write(&mut s, "web/package.json", "{}\n");
    write(&mut s, "web/inner/package.json", "{}\n");
    write(&mut s, "web/requirements-dev.txt", "x\n");
    write(&mut s, "web/setup.cfg", "\n");
    write(&mut s, "webby/deno.json", "{}\n");
    write(&mut s, "bin/x.sln", "\n");
    write(&mut s, "one/two/three/four/App.csproj", "\n");
    write(&mut s, "a/two/three/four/five/App.csproj", "\n");
    for (name, depth) in [("deep200.py", 200), ("deep201.py", 201)] {
        write(
            &mut s,
            name,
            &format!("x = {}{}\n", "[".repeat(depth), "]".repeat(depth)),
        );
    }
    let scan = s.step(json!({"do": "scan"}));
    s.step(json!({"do": "remove", "path": "app.py"}));
    s.step(json!({"do": "scan"}));
    let results = run("scan", s);
    let report = &results[scan]["ok"];
    let file = |name: &str| {
        let files = report["files"].as_array().expect("files");
        files
            .iter()
            .find(|f| f["path"] == name)
            .expect("the file")
            .clone()
    };
    assert!(
        file("declares.py")["symbols"]
            .as_array()
            .expect("symbols")
            .len()
            == 25
    );
    assert_eq!(file("invalid.py")["reason"], "invalid Python syntax");
    assert_eq!(file("null.py")["reason"], "binary");
    assert_eq!(file("limit.txt")["reason"], "");
    assert_eq!(file("large.py")["reason"], "size limit");
    assert_eq!(report["stacks"].as_array().expect("stacks").len(), 4);
}

#[test]
fn the_code_graph_follows_the_tree() {
    let mut s = Builder::default();
    let look = |s: &mut Builder| {
        s.step(json!({"do": "advance", "seconds": 5}));
        call(s, "reconcile", json!({}))
    };
    let still = look(&mut s);
    write(
        &mut s,
        "lib/shapes.py",
        "def area(): pass\ndef area(): pass\nclass Box:\n    def side(self): pass\n",
    );
    write(&mut s, "lib/copy.md", "same\n");
    write(&mut s, "lib/other.md", "same\n");
    let added = look(&mut s);
    call(
        &mut s,
        "query_knowledge",
        json!({"text": "area", "graph": "code"}),
    );
    // One declaration of two goes, one arrives and the rest move down a line.
    write(
        &mut s,
        "lib/shapes.py",
        "\ndef area(): pass\nclass Box:\n    def edge(self): pass\n",
    );
    look(&mut s);
    // Renamed with the same content: the entity stays the same one.
    s.step(json!({"do": "remove", "path": "lib/shapes.py"}));
    write(
        &mut s,
        "lib/figures.py",
        "\ndef area(): pass\nclass Box:\n    def edge(self): pass\n",
    );
    let renamed = look(&mut s);
    // Two files with the same content disappear: which one moved is anybody's guess.
    s.step(json!({"do": "remove", "path": "lib/copy.md"}));
    s.step(json!({"do": "remove", "path": "lib/other.md"}));
    write(&mut s, "lib/new.md", "same\n");
    look(&mut s);
    s.step(json!({"do": "remove", "path": "lib/figures.py"}));
    look(&mut s);
    // What came back continues the history it left.
    write(&mut s, "lib/figures.py", "def area(): pass\n");
    write(&mut s, "lib/figures2.py", "def broken(:\n");
    look(&mut s);
    call(&mut s, "discover_project", json!({}));
    call(
        &mut s,
        "query_knowledge",
        json!({"graph": "code", "historical": true, "limit": 200}),
    );
    s.step(json!({"do": "status"}));
    let results = run("graph", s);
    let changed = |step: usize| results[step]["ok"]["data"]["changed_paths"].clone();
    assert_eq!(changed(still), json!([]));
    assert_eq!(changed(added).as_array().expect("paths").len(), 3);
    assert_eq!(changed(renamed), json!(["lib/figures.py"]));
}

/// The parser of this runtime against Python's own on Python's standard library.
#[test]
fn real_python_declares_the_same_in_both_parsers() {
    let request = json!({"op": "python_symbols", "count": setting("ADK_PLANE_SOURCES", 150),
        "seed": setting("ADK_PLANE_SEED", 210)});
    let answer = oracle(&[request]).remove(0);
    let files = answer["files"].as_array().expect("files");
    let (mut valid, mut apart) = (0, Vec::new());
    for (index, file) in files.iter().enumerate() {
        let ours = python_symbols(file["text"].as_str().expect("text")).map(Value::from);
        let theirs = Some(file["symbols"].clone()).filter(|symbols| !symbols.is_null());
        if ours.is_some() && theirs.is_some() {
            assert_eq!(ours, theirs, "file {index}");
            valid += 1;
        } else if ours.is_some() != theirs.is_some() {
            // Only the files with a character missing may be judged differently.
            assert_eq!(index % 2, 1, "file {index}: valid for one parser only");
            apart.push((index, ours.is_some()));
        }
    }
    println!(
        "sources: {} texts, {valid} valid, apart {apart:?}",
        files.len()
    );
    assert!(valid * 2 >= files.len(), "{valid} of {}", files.len());
    assert!(apart.len() * 25 <= files.len(), "{apart:?}");
}

/// v2 gives up on these with a `RecursionError`; here they are read like any other file.
#[test]
fn nesting_as_deep_as_the_size_limit_does_not_end_the_program() {
    let scratch = Scratch::new("deep");
    let write = |name: &str, text: String| {
        std::fs::write(scratch.0.join(name), text).expect("written");
    };
    write("sum.py", format!("x = 1{}\n", "+1".repeat(131_000)));
    // The debug build this test runs in needs far more stack for each bracket than a release
    // build, which was measured with the 262,000 that fit in the largest file.
    write("open.py", "(".repeat(20_000));
    write("not.py", format!("x = {}1\n", "not ".repeat(65_000)));
    write("call.py", format!("x{}\n", "()".repeat(131_000)));
    write(
        "else.py",
        format!("if x: pass\n{}", "elif x: pass\n".repeat(20_000)),
    );
    let report = scan(&scratch.0).expect("scanned");
    assert_eq!(report["files"].as_array().expect("files").len(), 5);
}
