# WezTerm Tab/Pane 焦点持久化实现计划

## Context

用户使用 wezterm 的 mux server 模式（connect 模式），在关闭 GUI 窗口重新打开时，tab 和 pane 能够恢复，但焦点（当前激活的 tab 和 pane）无法恢复。需要实现自动保存和恢复焦点状态的功能。

**问题分析：**
- `MuxNotification::PaneFocused(PaneId)` 已存在，但只包含 pane_id，没有 tab/window 信息
- Tab 切换时只发送 `WindowInvalidated`，没有专门的焦点事件
- 这些通知都没有被转发到 Lua 层作为用户可监听的事件

**解决方案：** 增强现有通知并在 GUI 层转发到 Lua。

---

## Implementation Plan

### Step 1: 增强 MuxNotification::PaneFocused

**文件:** `mux/src/lib.rs`

将 `PaneFocused(PaneId)` 改为包含完整信息：

```rust
// 修改前
PaneFocused(PaneId),

// 修改后
PaneFocused {
    window_id: WindowId,
    tab_id: TabId,
    pane_id: PaneId,
},
```

### Step 2: 添加 TabFocused 通知

**文件:** `mux/src/lib.rs`

在 PaneFocused 之后添加新的通知类型：

```rust
TabFocused {
    window_id: WindowId,
    tab_id: TabId,
    pane_id: PaneId,  // 该 tab 中当前激活的 pane
},
```

### Step 3: 更新 mux/src/tab.rs

修改 `advise_focus_change()` 方法，发送增强后的通知。需要获取 window_id：

```rust
fn advise_focus_change(&mut self, prior: Option<Arc<dyn Pane>>) {
    let mux = Mux::get();
    let current = self.get_active_pane();
    match (prior, current) {
        (Some(prior), Some(current)) if prior.pane_id() != current.pane_id() => {
            prior.focus_changed(false);
            current.focus_changed(true);
            // 获取 window_id
            if let Some(window_id) = mux.window_containing_tab(self.id) {
                mux.notify(MuxNotification::PaneFocused {
                    window_id,
                    tab_id: self.id,
                    pane_id: current.pane_id(),
                });
            }
        }
        (None, Some(current)) => {
            current.focus_changed(true);
            if let Some(window_id) = mux.window_containing_tab(self.id) {
                mux.notify(MuxNotification::PaneFocused {
                    window_id,
                    tab_id: self.id,
                    pane_id: current.pane_id(),
                });
            }
        }
        (Some(prior), None) => {
            prior.focus_changed(false);
        }
        (Some(_), Some(_)) | (None, None) => {
            // no change
        }
    }
}
```

### Step 4: 更新 mux/src/window.rs

在 `set_active_without_saving()` 方法中添加 TabFocused 通知（带 guard）：

```rust
pub fn set_active_without_saving(&mut self, idx: usize) {
    assert!(idx < self.tabs.len());
    let changed = self.active != idx;
    if changed {
        if let Some(tab) = self.tabs.get(self.active) {
            if let Some(pane) = tab.get_active_pane() {
                pane.focus_changed(false);
            }
        }
    }
    self.active = idx;
    self.invalidate();

    // 仅在实际切换时发送通知
    if changed {
        if let Some(tab) = self.tabs.get(idx) {
            if let Some(pane) = tab.get_active_pane() {
                Mux::get().notify(MuxNotification::TabFocused {
                    window_id: self.id,
                    tab_id: tab.tab_id(),
                    pane_id: pane.pane_id(),
                });
            }
        }
    }
}
```

### Step 5: 更新 codec/src/lib.rs

**更新 PaneFocused 结构体：**

```rust
// 修改前
#[derive(Deserialize, Serialize, PartialEq, Debug)]
pub struct PaneFocused {
    pub pane_id: PaneId,
}

// 修改后
#[derive(Deserialize, Serialize, PartialEq, Debug)]
pub struct PaneFocused {
    pub window_id: WindowId,
    pub tab_id: TabId,
    pub pane_id: PaneId,
}
```

**添加 TabFocused 结构体：**

```rust
#[derive(Deserialize, Serialize, PartialEq, Debug)]
pub struct TabFocused {
    pub window_id: WindowId,
    pub tab_id: TabId,
    pub pane_id: PaneId,
}
```

**添加 Pdu 枚举变体：**

```rust
// 在 Pdu 枚举中添加
TabFocused(TabFocused),
```

**更新 pdu_id 映射：**

```rust
// 在 pdu_id! 宏中添加
TabFocused: 62,  // 使用下一个可用 ID
```

### Step 6: 更新 wezterm-mux-server-impl/src/dispatch.rs

**更新 PaneFocused 序列化（约 169 行）：**

```rust
Ok(Item::Notif(MuxNotification::PaneFocused { window_id, tab_id, pane_id })) => {
    Pdu::PaneFocused(codec::PaneFocused { window_id, tab_id, pane_id })
        .encode_async(&mut stream, 0)
        .await?;
    stream.flush().await.context("flushing PDU to client")?;
}
```

**添加 TabFocused 序列化：**

```rust
Ok(Item::Notif(MuxNotification::TabFocused { window_id, tab_id, pane_id })) => {
    Pdu::TabFocused(codec::TabFocused { window_id, tab_id, pane_id })
        .encode_async(&mut stream, 0)
        .await?;
    stream.flush().await.context("flushing PDU to client")?;
}
```

### Step 7: 更新 wezterm-client/src/pane/clientpane.rs

更新 PaneFocused 处理（约 217 行）：

```rust
Pdu::PaneFocused(PaneFocused { window_id, tab_id, pane_id }) => {
    log::trace!("advised of remote pane focus: {pane_id} in tab {tab_id} window {window_id}");
    let mux = Mux::get();
    if let Err(err) = mux.focus_pane_and_containing_tab(pane_id) {
        log::error!("Error reconciling remote PaneFocused notification: {err:#}");
    }
}
```

添加 TabFocused 处理：

```rust
Pdu::TabFocused(TabFocused { window_id, tab_id, pane_id }) => {
    log::trace!("advised of remote tab focus: {tab_id} pane {pane_id}");
    let mux = Mux::get();
    if let Err(err) = mux.focus_pane_and_containing_tab(pane_id) {
        log::error!("Error reconciling remote TabFocused notification: {err:#}");
    }
}
```

### Step 8: 更新 wezterm-gui/src/termwindow/mod.rs

**位置 1: mux_pane_output_event_callback（约 1467 行）**

更新 match 模式并添加 TabFocused：

```rust
// 修改前
MuxNotification::PaneFocused(pane_id) => { ... }

// 修改后
MuxNotification::PaneFocused { window_id, tab_id, pane_id } => {
    let _ = (window_id, tab_id, pane_id);
    // fall through to queue
}
```

添加 TabFocused：

```rust
MuxNotification::TabFocused { window_id, tab_id, pane_id } => {
    let _ = (window_id, tab_id, pane_id);
    // fall through to queue
}
```

**位置 2: TermWindowNotif::MuxNotification 处理（约 1197 行）**

在 match 块中添加：

```rust
MuxNotification::PaneFocused { window_id, tab_id, pane_id } => {
    let _ = (window_id, tab_id);
    self.emit_window_event("pane-focus-changed", Some(pane_id));
    self.update_title_post_status();
}
MuxNotification::TabFocused { window_id, tab_id, pane_id } => {
    let _ = (window_id, tab_id);
    self.emit_window_event("tab-focus-changed", Some(pane_id));
}
```

### Step 9: 更新其他 match 模式

**mux/src/tmux_commands.rs（2 处）：**

```rust
// 第 345 行
mux.notify(MuxNotification::PaneFocused {
    window_id,  // 需要从上下文获取
    tab_id: tab.tab_id(),
    pane_id: local_pane.pane_id(),
});

// 第 570 行
MuxNotification::PaneFocused { pane_id, .. } => { ... }
```

**wezterm-gui/src/frontend.rs（约 80 行）：**

```rust
MuxNotification::PaneFocused { pane_id, .. } => {
    promise::spawn::spawn_into_main_thread(async move {
        let mux = Mux::get();
        if let Err(err) = mux.focus_pane_and_containing_tab(pane_id) {
            log::error!("Error reconciling PaneFocused notification: {err:#}");
        }
    })
    .detach();
}
```

### Step 10: wezterm.lua 配置

**文件:** `~/.config/wezterm/wezterm.lua`

```lua
local wezterm = require 'wezterm'
local io = require 'io'
local os = require 'os'

local focus_state_file = os.getenv('HOME') .. '/.wezterm_focus_state'

local function save_focus_state(tab_id, pane_id)
  local f = io.open(focus_state_file, 'w')
  if f then
    f:write(string.format('%d\n%d', tab_id, pane_id))
    f:close()
  end
end

local function load_focus_state()
  local f = io.open(focus_state_file, 'r')
  if f then
    local content = f:read('*a')
    f:close()
    local tab_id, pane_id = content:match('(%d+)\n(%d+)')
    if tab_id and pane_id then
      return tonumber(tab_id), tonumber(pane_id)
    end
  end
  return nil, nil
end

wezterm.on('tab-focus-changed', function(window, pane)
  save_focus_state(pane:tab_id(), pane:pane_id())
end)

wezterm.on('pane-focus-changed', function(window, pane)
  save_focus_state(pane:tab_id(), pane:pane_id())
end)

wezterm.on('window-focus-changed', function(window)
  if window:is_focused() then
    local tab_id, pane_id = load_focus_state()
    if tab_id and pane_id then
      -- 需要通过 wezterm cli 恢复焦点
      -- 这是一个异步操作，可能需要延迟执行
      wezterm.sleep_ms(100)
      window:perform_action(
        wezterm.action.ActivateTab(tab_id),
        pane
      )
    end
  end
end)
```

---

## Critical Files to Modify (9 files)

| 文件 | 修改内容 |
|------|----------|
| `mux/src/lib.rs` | 增强 PaneFocused，添加 TabFocused |
| `mux/src/tab.rs` | 更新 advise_focus_change() 发送增强通知 |
| `mux/src/window.rs` | 在 set_active_without_saving() 发送 TabFocused（带 guard） |
| `codec/src/lib.rs` | 更新 PaneFocused struct，添加 TabFocused struct |
| `wezterm-mux-server-impl/src/dispatch.rs` | 序列化两个通知到 wire |
| `wezterm-client/src/pane/clientpane.rs` | 处理新的 PaneFocused/TabFocused |
| `wezterm-gui/src/termwindow/mod.rs` | 两处：mux_pane_output_event_callback + TermWindowNotif::MuxNotification |
| `mux/src/tmux_commands.rs` | 更新 2 处 PaneFocused match 模式 |
| `wezterm-gui/src/frontend.rs` | 更新 PaneFocused match 模式 |

---

## Tests

### Required Unit Tests

**codec/src/lib.rs:**

```rust
#[test]
fn pane_focused_roundtrip() {
    let original = PaneFocused {
        window_id: 1,
        tab_id: 2,
        pane_id: 3,
    };
    let encoded = bincode::serialize(&original).unwrap();
    let decoded: PaneFocused = bincode::deserialize(&encoded).unwrap();
    assert_eq!(original, decoded);
}

#[test]
fn tab_focused_roundtrip() {
    let original = TabFocused {
        window_id: 1,
        tab_id: 2,
        pane_id: 3,
    };
    let encoded = bincode::serialize(&original).unwrap();
    let decoded: TabFocused = bincode::deserialize(&encoded).unwrap();
    assert_eq!(original, decoded);
}
```

**mux/src/tab.rs（在 #[cfg(test)] mod tests 中）:**

```rust
#[test]
fn advise_focus_change_sends_notification() {
    // 需要设置 Mux 实例和 Tab
    // 验证 PaneFocused 通知包含正确的 window_id, tab_id, pane_id
}
```

**mux/src/window.rs:**

```rust
#[test]
fn set_active_sends_tab_focused_on_change() {
    // 验证 TabFocused 仅在 active != idx 时发送
}

#[test]
fn set_active_skips_notification_on_same_tab() {
    // 验证 TabFocused 在 idx == active 时不发送
}
```

---

## Verification

1. **编译 wezterm：**
   ```bash
   cd ~/apps/wezterm
   cargo build --release
   ```

2. **运行测试：**
   ```bash
   cargo test --package codec -- pane_focused --nocapture
   cargo test --package codec -- tab_focused --nocapture
   ```

3. **测试事件是否触发：**
   - 在 wezterm.lua 中添加 `wezterm.log_info()` 输出
   - 切换 tab，检查日志是否有 "tab-focus-changed"
   - 切换 pane，检查日志是否有 "pane-focus-changed"

4. **测试 mux server 模式：**
   - 启动 mux server
   - 用 wezterm connect 连接
   - 在另一个终端运行 `wezterm cli activate-pane-direction`
   - 验证焦点在 GUI 中正确切换

5. **测试焦点恢复：**
   - 切换到某个 tab/pane
   - 关闭 GUI 窗口
   - 重新打开 wezterm
   - 验证焦点是否恢复到正确的 tab/pane

---

## Alternative Approaches (Rejected)

1. **定时轮询保存焦点** - 不优雅，可能有性能问题
2. **在快捷键层面包装保存逻辑** - 只对键盘操作有效，鼠标点击 tab 不触发
3. **保留旧的 PaneFocused 格式** - 会破坏 wire protocol 一致性

---

## GSTACK REVIEW REPORT

| Review | Trigger | Why | Runs | Status | Findings |
|--------|---------|-----|------|--------|----------|
| CEO Review | `/plan-ceo-review` | Scope & strategy | 0 | — | — |
| Codex Review | `/codex review` | Independent 2nd opinion | 0 | — | — |
| Eng Review | `/plan-eng-review` | Architecture & tests (required) | 1 | ISSUES_RESOLVED | 11 issues identified, plan updated |
| Design Review | `/plan-design-review` | UI/UX gaps | 0 | — | — |

**VERDICT:** ENG REVIEW COMPLETE — Plan updated with all corrections.

### Key Review Decisions

- **Scope:** Expanded to 9 files (wire protocol sync required)
- **Wire protocol:** Hard break (acceptable for personal project)
- **Events:** Send both TabFocused and PaneFocused to mux clients
- **TabFocused guard:** Only send when tab actually changes
- **Tests:** Unit tests for codec serialization (critical)