#!/bin/bash
cd ~/Downloads/GitHub/config-manager-auto-update

echo "=== 拉取最新代码 ==="
git pull

echo -e "\n=== 更新版本号到 2.1.0-beta ==="
sed -i '' 's/version = "2.0.0"/version = "2.1.0-beta"/' Cargo.toml

echo -e "\n=== 编译 Release 版本 ==="
cargo build --release

if [ $? -eq 0 ]; then
    echo -e "\n✅ 编译成功"
    ls -lh target/release/singbox-manager
    echo -e "\n安装到 bin/ 目录..."
    cp target/release/singbox-manager bin/
    echo "✅ 完成"
else
    echo "❌ 编译失败"
    exit 1
fi
