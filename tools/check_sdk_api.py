# SPDX-License-Identifier: GPL-3.0-only
"""Conservative source inventory for rustfmt-formatted facade declarations.

Complements compiled consumers. Inspect differences before explicitly refreshing
the baseline. This does not infer type equivalence or transitive API changes.
"""
import argparse
import re
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1] / "crates"
FFI = ROOT / "kilox-ffi"
CHECKPOINT = FFI / "public-api.txt"


def normalize(text):
    return re.sub(r",?\s*\)", ")", " ".join(text.split()))


def declarations(source, host=False):
    source = source.split("#[cfg(test)]")[0]
    source = re.sub(r"(?m)^(impl [^{]+)\{\}", r"\1{\n}", source)
    source = re.sub(r"(?m)^\s*//[^\n]*", "", source)
    if not host:
        for item in re.findall(r"(?m)^\s*pub use [^;]+;", source):
            yield normalize(item)
    pattern = r"(?m)^((?:#\[[^\n]*\]\n)*)(pub (?:enum|struct|trait) \w+[^{]*|impl [^{\n]+)\{(.*?)^\}"
    for attrs, head, body in re.findall(pattern, source, re.S):
        trait = head.startswith("pub trait")
        if trait != host:
            continue
        name = normalize(head)
        if name.startswith("impl "):
            if " for " in name:
                owner = name.split(" for ")[-1]
                if not host and re.search(rf"pub (?:struct|enum) {owner}\b", source):
                    yield name
                continue
        else:
            yield normalize(attrs + head)
        if head.startswith("pub struct"):
            for field in re.findall(r"(?m)^    pub .+", body):
                yield name + " " + normalize(field)
        elif head.startswith("pub enum"):
            for variant in re.split(r"(?m)(?=^    [A-Z])", body):
                if variant.strip():
                    yield name + " " + normalize(variant)
        else:
            prefix = "fn" if trait else "pub fn"
            for attrs, sig, end in re.findall(
                rf"(?m)^((?:    #\[[^\n]*\]\n)*)    ({prefix} [^;{{]+)([;{{])", body
            ):
                kind = " required" if end == ";" else ""
                yield name + " " + normalize(attrs + sig) + kind


def inventory():
    features = tomllib.loads((FFI / "Cargo.toml").read_text(encoding="utf8"))["features"]
    for feature, values in features.items():
        yield f"feature {feature} = {values}"
    for path in (FFI / "src").rglob("*.rs"):
        if "test" in path.stem:
            continue
        source = path.read_text(encoding="utf8")
        if path.name == "engine.rs":
            if not re.search(r'#\[cfg\(feature = "workbench"\)\]\s+mod workbench;', source):
                raise ValueError("Review workbench feature isolation")
        mode = "workbench" if path.stem == "workbench" else "minimal+default"
        for item in declarations(source):
            yield mode + " " + item
    for path in (ROOT / "kilox-host/src").rglob("*.rs"):
        for item in declarations(path.read_text(encoding="utf8"), host=True):
            yield "host " + item


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--write", action="store_true")
    args = parser.parse_args()
    sample = "impl Engine {\n    pub fn tick(&self) -> u32 { 0 }\n}\n"
    required = set(declarations(sample))
    if (not required or required <= set(declarations(sample.replace("u32", "u64")))
            or required <= set(declarations(sample.replace("pub fn", "fn")))
            or not required <= set(declarations(sample.replace("    pub", "    pub fn add() {}\n    pub")))):
        raise ValueError("API inventory self-test failed")
    current = set(inventory())
    if args.write:
        CHECKPOINT.write_text("\n".join(sorted(current)) + "\n", encoding="utf8", newline="\n")
    expected = set(CHECKPOINT.read_text(encoding="utf8").splitlines())
    for item in sorted(current - expected):
        print("Review addition:", item)
    required_additions = {x for x in current - expected if x.endswith(" required")}
    if required_additions:
        raise SystemExit("New required host methods need compatibility review")
    if removed := expected - current:
        raise SystemExit("Review missing or changed declarations:\n" + "\n".join(sorted(removed)))
    print(f"Verified {len(expected)} SDK declarations")


if __name__ == "__main__":
    main()
