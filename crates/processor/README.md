# Desktop

[English](README.md) · [简体中文](README.zh-CN.md)

Windows / macOS. Linux: CLI only.

Install [Smart Build](https://github.com/nowaytouse/smart-build) once per lock revision. Run in Bash or Git Bash.

```sh
cargo install --locked --git https://github.com/nowaytouse/smart-build.git --rev "$(cat SmartBuild.lock)" smart-build
cargo app
```

Open `ScriptHub.app`, or `script-hub-gui.exe` with `ScriptHub.resources/`.

Development packages are not notarized.

[Templates](../../docs/TEMPLATES.md) · [Changes](../../CHANGELOG.md) · [Privacy](../../PRIVACY.md)
