# 修改计划：在 mux server 模式下支持获取进程信息

## Context

用户希望在 wezterm GUI 作为客户端连接 mux server 时，能够通过 `pane:get_foreground_process_info()` 等 Lua API 获取远程 pane 的进程信息。当前架构中，`ClientPane` 类型未实现这些方法，导致在 mux server 模式下返回 `nil`。

## 问题分析

1. **架构**：GUI 客户端 → RPC → mux server
2. **当前状态**：`ClientPane`（`wezterm-client/src/pane/clientpane.rs`）使用 `Pane` trait 的默认实现，`get_foreground_process_name()` 和 `get_tty_name()` 返回 `None`
3. **根本原因**：进程信息存在于 mux server 端的 `LocalPane` 中，需要通过 RPC 请求获取

## 选择方案：独立 RPC 调用

优点：
- 只在 Lua 实际调用时才发起请求
- 不影响现有渲染更新性能
- 实现逻辑清晰

关键技术点：`ClientPane` 中已有使用 `promise::spawn::block_on` 进行同步 RPC 调用的先例（见 `PaneWriter::write` 方法，line 651），可以复用此模式。

## 详细修改步骤

### Step 1: 添加 PDU 类型（`codec/src/lib.rs`）

在 `pdu!` 宏之前添加结构定义（约 line 506 之前）：

```rust
#[derive(Deserialize, Serialize, PartialEq, Debug)]
pub struct GetPaneProcessInfo {
    pub pane_id: PaneId,
}

#[derive(Deserialize, Serialize, PartialEq, Debug)]
pub struct GetPaneProcessInfoResponse {
    pub pane_id: PaneId,
    pub foreground_process_name: Option<String>,
    pub tty_name: Option<String>,
}
```

在 `pdu!` 宏中添加新类型（约 line 450-505）：

```rust
pdu! {
    // ... 现有类型 ...
    GetPaneProcessInfo: 63,
    GetPaneProcessInfoResponse: 64,
}
```

更新 `CODEC_VERSION`（约 line 444）：

```rust
pub const CODEC_VERSION: usize = 46;  // 从 45 升级
```

### Step 2: 添加 RPC 方法（`wezterm-client/src/client.rs`）

在 `Client` impl 的 RPC 方法列表中添加（约 line 1391 之后）：

```rust
rpc!(get_pane_process_info, GetPaneProcessInfo, GetPaneProcessInfoResponse);
```

### Step 3: 服务端处理（`wezterm-mux-server-impl/src/sessionhandler.rs`）

在 `handle_pdu` 方法的 match 分支中添加（参考 `GetPaneDirection` 的处理模式，约 line 587-611）：

```rust
Pdu::GetPaneProcessInfo(GetPaneProcessInfo { pane_id }) => {
    spawn_into_main_thread(async move {
        catch(
            move || {
                let mux = Mux::get();
                let pane = mux
                    .get_pane(pane_id)
                    .ok_or_else(|| anyhow!("no such pane {}", pane_id))?;

                let foreground_process_name = pane.get_foreground_process_name(CachePolicy::AllowStale);
                let tty_name = pane.tty_name();

                Ok(Pdu::GetPaneProcessInfoResponse(GetPaneProcessInfoResponse {
                    pane_id,
                    foreground_process_name,
                    tty_name,
                }))
            },
            send_response,
        )
    })
    .detach();
}
```

需要添加的 import（如果还没有）：
```rust
use mux::pane::CachePolicy;
```

### Step 4: 客户端 Pane 实现（`wezterm-client/src/pane/clientpane.rs`）

在 `impl Pane for ClientPane` 中添加两个方法（约 line 550 之后，在现有方法附近）：

```rust
fn get_foreground_process_name(&self, _policy: CachePolicy) -> Option<String> {
    promise::spawn::block_on(self.client.client.get_pane_process_info(GetPaneProcessInfo {
        pane_id: self.remote_pane_id,
    }))
    .ok()
    .and_then(|resp| resp.foreground_process_name)
}

fn tty_name(&self) -> Option<String> {
    promise::spawn::block_on(self.client.client.get_pane_process_info(GetPaneProcessInfo {
        pane_id: self.remote_pane_id,
    }))
    .ok()
    .and_then(|resp| resp.tty_name)
}
```

需要添加的 imports：
```rust
use codec::{GetPaneProcessInfo, GetPaneProcessInfoResponse};
use mux::pane::CachePolicy;
```

### Step 5: 恢复 wezterm.lua 配置

将 `wezterm.lua` 中的事件处理改回使用 `get_foreground_process_info()` 或 `get_foreground_process_name()`。

## 涉及的关键文件

| 文件路径 | 修改内容 |
|---------|---------|
| `codec/src/lib.rs` | 添加 `GetPaneProcessInfo`、`GetPaneProcessInfoResponse` 结构，更新 `CODEC_VERSION` |
| `wezterm-client/src/client.rs` | 添加 `get_pane_process_info` RPC 方法 |
| `wezterm-client/src/pane/clientpane.rs` | 实现 `get_foreground_process_name()`、`tty_name()` 方法 |
| `wezterm-mux-server-impl/src/sessionhandler.rs` | 添加 `GetPaneProcessInfo` PDU 处理 |
| `~/.config/wezterm/wezterm.lua` | 恢复原有的分屏事件逻辑 |

## 验证方法

1. 编译：
   ```bash
   cd ~/apps/wezterm && cargo build --release
   ```

2. 重启 mux server：
   ```bash
   systemctl --user restart wezterm-mux-server
   ```

3. 启动新 wezterm GUI 并测试：
   - 打开新 wezterm 窗口
   - 触发分屏事件（`leader + s`）
   - 查看日志确认进程信息已获取：
     ```bash
     tail -f /run/user/1000/wezterm/wezterm-gui-log-*.txt | grep split
     ```

4. 验证 CLI 也能工作：
   ```bash
   ~/apps/wezterm/target/release/wezterm cli --prefer-mux list --format json | jq '.[].tty_name'
   ```