---统一判断 LSP 返回路径属于工作区、依赖还是外部位置
local Path = require('vv-utils.path')
local M = {}

---返回规范化路径的来源分类
---@param client vim.lsp.Client
---@param path string 原生路径或规范化传输路径
---@param config VVMcpLspConfig 已规格化的 LSP 配置
---@return 'workspace'|'dependency'|'external' origin
function M.classify(client, path, config)
  local wire_path = Path.key(path)
  for _, marker in ipairs(config.dependency_markers) do
    if wire_path:find(marker:gsub('\\', '/'), 1, true) then return 'dependency' end
  end

  if client.root_dir and Path.relative(client.root_dir, path) then return 'workspace' end
  for _, folder in ipairs(client.workspace_folders or {}) do
    if Path.relative(Path.from_uri(folder.uri), path) then return 'workspace' end
  end
  return 'external'
end

return M
