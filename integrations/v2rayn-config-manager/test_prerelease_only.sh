#!/usr/bin/env bash
cd ~/Downloads/GitHub/config-manager-auto-update

echo "=== 编译 Release 版本 ==="
cargo build --release 2>&1 | tail -5

if [ $? -ne 0 ]; then
    echo "❌ 编译失败"
    exit 1
fi

echo -e "\n✅ 编译成功"
cp target/release/singbox-manager bin/

echo -e "\n=== 立即执行测试更新 ==="
echo "测试配置: 仅预发布版本"
./bin/singbox-manager --once --config config.json

echo -e "\n=== 验证安装的版本 ==="
if [ -f "/usr/local/bin/sing-box" ]; then
    /usr/local/bin/sing-box version
fi

if [ -f "$HOME/Applications/v2rayN/bin/sing-box" ]; then
    echo "V2rayN sing-box:"
    "$HOME/Applications/v2rayN/bin/sing-box" version
fi
