# Command Palette 后台命令执行功能

## Context

用户希望在 wezterm 的 command palette 中直接输入命令并执行，让命令在当前 pane 的工作目录下作为后台任务运行。例如：当前 pane 正在 claude 对话，输入 `!zed .` 可以用 zed 打开当前目录查看代码变更。

用户使用 mux server 模式：wezterm-gui 连接到 systemd user service 启动的 mux server。

## 实现方案

### 目标文件

**主要修改：** `/home/wyx/apps/wezterm/wezterm-gui/src/termwindow/palette.rs`

### 具体修改

#### 1. 添加 import

```rust
use mux::pane::CachePolicy;
use std::process::Command;
use wezterm_toast_notification::ToastNotification;
```

#### 2. 修改 `key_down` 方法的 Enter 处理（约行 622）

当输入以 `!` 开头时，解析命令并在后台执行：

```rust
(KeyCode::Enter, KeyModifiers::NONE) => {
    let selection = self.selection.borrow();

    // 如果以 ! 开头，执行后台命令
    if selection.starts_with("!") {
        let cmd_str = selection[1..].trim();
        if !cmd_str.is_empty() {
            // 获取当前 pane 的工作目录
            let cwd = term_window
                .get_active_pane_or_overlay()
                .and_then(|pane| pane.get_current_working_dir(CachePolicy::FetchImmediate))
                .and_then(|url| url.to_file_path().ok());

            // 用 shell 包装执行（支持复杂命令语法）
            let mut cmd = Command::new("sh");
            cmd.args(["-c", cmd_str]);
            if let Some(dir) = cwd {
                cmd.current_dir(dir);
            }

            // 后台执行，失败时显示 toast 通知
            if let Err(err) = cmd.spawn() {
                ToastNotification {
                    title: "Command failed".to_string(),
                    message: format!("Failed to run '{}': {}", cmd_str, err),
                    url: None,
                    timeout: Some(std::time::Duration::from_secs(5)),
                }.show();
            }
        }
        term_window.cancel_modal();
        return Ok(true);
    }

    // 原有的搜索匹配逻辑保持不变
    // ...
}
```

### 关键点

1. **使用 shell 包装** - `sh -c <cmd>` 支持管道、重定向等 shell 特性
2. **工作目录** - 通过 `pane.get_current_working_dir(CachePolicy::FetchImmediate)` 获取
3. **后台执行** - `spawn()` 不等待进程完成
4. **GUI 进程执行** - 命令在 wezterm-gui 进程中执行，继承 GUI 的环境变量（包括 PATH）

### 环境变量说明

GUI 进程通过 `wezterm connect` 连接 mux server 时，GUI 进程继承登录时的完整环境变量（包括 PATH），能找到 `zed` 等程序。

### 使用示例

- `!zed .` - 在当前目录打开 zed
- `!code --new-window .` - 在当前目录打开 VS Code
- `!firefox https://example.com` - 用 firefox 打开网址
- `!ls > /tmp/out.txt` - 支持管道重定向

## 验证方法

1. 编译 wezterm：`cargo build --release`
2. 运行新版本 wezterm-gui
3. 打开 command palette（默认 Ctrl+Shift+P）
4. 输入 `!zed .` 测试是否在当前目录打开 zed
5. 在不同工作目录的 pane 中测试工作目录是否正确传递
6. 输入 `!nonexistent_command` 测试是否显示错误通知
7. 输入 `!` 测试是否正常关闭（无崩溃）

## NOT in Scope

- **Windows 支持** - 使用 `sh -c` 是 Unix 特有的
- **配置选项** - 无配置选项禁用 `!` 前缀功能
- **命令历史** - 不记录之前运行的 `!` 命令
- **Tab 补全** - 无 shell 风格的 tab 补全

## 已知限制

- SSH pane 中 cwd 可能无法获取（非本地路径），命令会在 GUI 进程的 cwd 执行

## GSTACK REVIEW REPORT

| Review | Trigger | Why | Runs | Status | Findings |
|--------|---------|-----|------|--------|----------|
| CEO Review | `/plan-ceo-review` | Scope & strategy | 0 | — | — |
| Codex Review | `/codex review` | Independent 2nd opinion | 0 | — | — |
| Eng Review | `/plan-eng-review` | Architecture & tests (required) | 1 | CLEAN | 1 issue (error feedback added) |
| Design Review | `/plan-design-review` | UI/UX gaps | 0 | — | — |

**VERDICT:** ENG REVIEW CLEARED — ready to implement

---

## Completion Summary

- Step 0: Scope Challenge — scope accepted as-is
- Architecture Review: 1 issue found (error feedback → toast notification added)
- Code Quality Review: 0 issues
- Test Review: Manual testing selected (GUI component)
- Performance Review: 0 issues
- Lake Score: 2/2 recommendations chose complete option (error feedback, manual testing)