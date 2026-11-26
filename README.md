# HGameInject

Windows 平台游戏注入与模块配置工具。配置界面由纯 Rust 调用 WinUI 3 构建，不再包含 HTTP、浏览器或 WebUI。

## 构建

```powershell
cargo build
```

构建会同时生成：

- `target/debug/HGameInject.exe`
- `target/debug/HGameInjectConfigurator.exe`
- `target/debug/hgameinject.dll`

WinUI 3 使用 self-contained 模式，运行时依赖同时生成在 `target/debug`。

## 启动

启动主程序会自动打开独立的 WinUI 3 配置窗口：

```powershell
.\target\debug\HGameInject.exe
```

也可以直接启动配置窗口，由它自动拉起本地后端：

```powershell
.\target\debug\HGameInjectConfigurator.exe
```

## 参数

```text
--config-dir <PATH>   指定配置目录
--scan-all            忽略目标目录限制
--headless            只启动本地配置后端
--pipe <NAME>         指定命名管道端点
--ui <PATH>           指定配置窗口程序路径
```

## 配置

- `common/config/ClientConfig.toml`
- `common/config/CommonConfig.toml`
- `common/config/modules/*.json`

配置窗口包含目标进程、模块参数和客户端设置三个页面。
