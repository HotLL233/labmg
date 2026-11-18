import type { PermissionData } from './native-admin'

interface CsvLine { row: number; cells: string[] }
export interface UserImportRow { username: string; display_name?: string; role: string; password?: string; sourceRow: number; sourceColumns: Record<string, string> }
const column = (index: number) => { let name = ''; for (let n = index + 1; n; n = Math.floor((n - 1) / 26)) name = String.fromCharCode(65 + (n - 1) % 26) + name; return name }

// Keep cell text and original row numbers; account names and passwords must not undergo spreadsheet type coercion.
export function parseAccountCsv(input: string): CsvLine[] {
  const rows: CsvLine[] = []; let cells: string[] = [], cell = '', quoted = false, closed = false, line = 1, start = 1
  const finishCell = () => { cells.push(cell); cell = ''; closed = false }
  const finishRow = () => { finishCell(); if (cells.some(value => value.trim() !== '')) rows.push({ row: start, cells }); cells = []; start = line + 1 }
  const invalid = (message: string): never => { throw Error(`第 ${line} 行 ${column(cells.length)} 列：${message}`) }
  const text = input.replace(/^\uFEFF/, '')
  for (let index = 0; index < text.length; index++) {
    const char = text[index]
    if (quoted) {
      if (char === '"') { if (text[index + 1] === '"') { cell += '"'; index++ } else { quoted = false; closed = true } }
      else if (char === '\r' || char === '\n') { if (char === '\r' && text[index + 1] === '\n') index++; cell += '\n'; line++ }
      else cell += char
      continue
    }
    if (char === ',') { finishCell(); continue }
    if (char === '\r' || char === '\n') { if (char === '\r' && text[index + 1] === '\n') index++; finishRow(); line++; continue }
    if (closed) { if (char !== ' ' && char !== '\t') invalid('结束引号之后只能是逗号或换行。'); continue }
    if (char === '"') { if (cell) invalid('双引号只能出现在单元格开头。'); quoted = true; continue }
    cell += char
  }
  if (quoted) invalid('引号未闭合。')
  if (cells.length || cell || closed) finishRow()
  return rows
}

export function userImportRows(text: string, permissions: PermissionData): UserImportRow[] {
  const parsed = parseAccountCsv(text)
  if (parsed.length < 2) throw Error('CSV 没有账号数据，请保留表头并填写至少一条账号。')
  if (parsed.length > 201) throw Error('每次最多导入 200 条账号。')
  const aliases: Record<string, string> = { 登录账号: 'username', 账号: 'username', username: 'username', login: 'username', 人员姓名: 'display_name', 姓名: 'display_name', display_name: 'display_name', name: 'display_name', 角色代码: 'role', 角色: 'role', role: 'role', roles: 'role', 密码: 'password', password: 'password' }
  const fields = parsed[0].cells.map((value, index) => { const field = aliases[value.trim()]; if (!field) throw Error(`表头 ${column(index)} 列无法识别。`); return field })
  if (new Set(fields).size !== fields.length) throw Error('CSV 存在重复列。')
  if (!fields.includes('username') || !fields.includes('role')) throw Error('CSV 必须包含登录账号和角色列。')
  const sourceColumns = Object.fromEntries(fields.map((field, index) => [field, column(index)])), seen = new Set<string>()
  const normalized = (value: string) => value.normalize('NFKC').trim().toLowerCase()
  return parsed.slice(1).map(entry => {
    if (entry.cells.length !== fields.length) throw Error(`第 ${entry.row} 行列数不符，含逗号的内容须用双引号包围。`)
    const row: Record<string, string> = Object.fromEntries(fields.map((field, index) => [field, field === 'password' ? entry.cells[index] : entry.cells[index].trim()]))
    if (!row.username || seen.has(row.username)) throw Error(`第 ${entry.row} 行登录账号为空或重复。`)
    seen.add(row.username)
    const roles = row.role.split(/[,，、;；\s]+/).filter(Boolean).map(value => {
      const named = permissions.roles.filter(role => normalized(permissions.roleNames[role.role] || role.role) === normalized(value))
      const matches = named.length ? named : permissions.roles.filter(role => normalized(role.role) === normalized(value))
      if (matches.length !== 1) throw Error(`第 ${entry.row} 行角色不存在或有歧义。`)
      return matches[0].role
    })
    if (!roles.length) throw Error(`第 ${entry.row} 行至少填写一个有效角色。`)
    return { ...row, username: row.username, role: [...new Set(roles)].join(','), sourceRow: entry.row, sourceColumns }
  })
}
