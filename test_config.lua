-- WezTerm test config
local wezterm = require 'wezterm'
local act = wezterm.action

return {
  keys = {
    -- Move pane to tab 1-9
    { key = '1', mods = 'CTRL|SHIFT|ALT', action = act.MovePaneToTab(1) },
    { key = '2', mods = 'CTRL|SHIFT|ALT', action = act.MovePaneToTab(2) },
    { key = '3', mods = 'CTRL|SHIFT|ALT', action = act.MovePaneToTab(3) },
    -- Create new tab
    { key = 't', mods = 'CTRL|SHIFT', action = act.SpawnTab 'CurrentPaneDomain' },
    -- Split pane
    { key = 'h', mods = 'CTRL|SHIFT', action = act.SplitHorizontal { domain = 'CurrentPaneDomain' } },
    { key = 'v', mods = 'CTRL|SHIFT', action = act.SplitVertical { domain = 'CurrentPaneDomain' } },
  },
}