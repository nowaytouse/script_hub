#!/usr/bin/env python3
"""Scope the X25519-only exception for RUSTSEC-2026-0620 to its verified graph."""

import json
import subprocess
import sys
import unittest


def exception_applies(metadata):
    packages = {p["id"]: p for p in metadata["packages"]}
    nodes = {n["id"]: n for n in metadata["resolve"]["nodes"]}
    expected = {
        "curve25519-dalek": ("4.1.3", {"alloc", "precomputed-tables", "zeroize"}, "x25519-dalek"),
        "x25519-dalek": ("2.0.1", {"alloc", "default", "precomputed-tables", "static_secrets", "zeroize"}, "age"),
        "age": ("0.11.5", {"armor"}, "rust_processor"),
    }
    for name, (version, features, parent) in expected.items():
        matches = [p for p in packages.values() if p["name"] == name]
        if len(matches) != 1:
            return False
        package = matches[0]
        node = nodes.get(package["id"])
        if (package["version"] != version or package["source"] != "registry+https://github.com/rust-lang/crates.io-index"
                or node is None or set(node["features"]) != features):
            return False
        parents = [packages[n["id"]] for n in nodes.values() if package["id"] in n["dependencies"]]
        if len(parents) != 1 or parents[0]["name"] != parent:
            return False
        if parent == "rust_processor" and parents[0]["id"] not in metadata["workspace_members"]:
            return False
    return True


class GraphTests(unittest.TestCase):
    def fixture(self):
        names = ["rust_processor", "age", "x25519-dalek", "curve25519-dalek"]
        versions = ["1", "0.11.5", "2.0.1", "4.1.3"]
        features = [[], ["armor"], ["alloc", "default", "precomputed-tables", "static_secrets", "zeroize"], ["alloc", "precomputed-tables", "zeroize"]]
        return {"workspace_members": [names[0]], "packages": [
            {"id": n, "name": n, "version": v, "source": None if i == 0 else "registry+https://github.com/rust-lang/crates.io-index"}
            for i, (n, v) in enumerate(zip(names, versions))], "resolve": {"nodes": [
                {"id": n, "features": features[i], "dependencies": names[i + 1:i + 2]}
                for i, n in enumerate(names)]}}

    def test_only_verified_graph_is_allowed(self):
        graph = self.fixture()
        self.assertTrue(exception_applies(graph))
        graph["resolve"]["nodes"][0]["dependencies"].append("curve25519-dalek")
        self.assertFalse(exception_applies(graph))
        graph = self.fixture()
        graph["packages"][-1]["version"] = "4.1.4"
        self.assertFalse(exception_applies(graph))
        graph = self.fixture()
        graph["resolve"]["nodes"][1]["features"].append("ssh")
        self.assertFalse(exception_applies(graph))


if __name__ == "__main__":
    if sys.argv[1:] == ["--test"]:
        unittest.main(argv=[sys.argv[0]])
    else:
        metadata = json.loads(subprocess.check_output(["cargo", "metadata", "--locked", "--all-features", "--format-version", "1"]))
        vulnerable = any(p["name"] == "curve25519-dalek" and p["version"] == "4.1.3" for p in metadata["packages"])
        command = ["cargo", "audit", "--file", "Cargo.lock", "--deny", "unsound", "--deny", "yanked"]
        if vulnerable:
            if not exception_applies(metadata):
                sys.exit("RUSTSEC-2026-0620 dependency graph changed; review the exception")
            print("RUSTSEC-2026-0620: verified X25519-only graph; upstream excludes X25519", flush=True)
            command += ["--ignore", "RUSTSEC-2026-0620"]
        sys.exit(subprocess.call(command))
