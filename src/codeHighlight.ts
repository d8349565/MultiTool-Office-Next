// Lightweight zero-dependency single-pass syntax highlighter for code/config file previews.
// Outputs plain token tuples rendered as safe React spans (never innerHTML).

export type TokenKind = 'plain' | 'kw' | 'str' | 'num' | 'com' | 'key' | 'tag' | 'type';
export type Token = [TokenKind, string];

const CODE_LANGS = new Set([
  'json', 'ts', 'tsx', 'js', 'jsx', 'rs', 'py', 'sql', 'css', 'html', 'htm', 'xml', 'yaml', 'yml', 'toml', 'ini',
]);

export function isHighlightable(language?: string): boolean {
  return !!language && CODE_LANGS.has(language.toLowerCase());
}

const KEYWORDS: Record<string, Set<string>> = {
  js: new Set(['const', 'let', 'var', 'function', 'return', 'if', 'else', 'for', 'while', 'switch', 'case', 'break', 'continue', 'import', 'export', 'from', 'default', 'async', 'await', 'try', 'catch', 'finally', 'throw', 'new', 'class', 'extends', 'typeof', 'instanceof', 'in', 'of', 'true', 'false', 'null', 'undefined', 'interface', 'type', 'enum', 'implements', 'private', 'public', 'readonly', 'as', 'void']),
  rs: new Set(['fn', 'let', 'mut', 'const', 'static', 'pub', 'struct', 'enum', 'impl', 'trait', 'for', 'in', 'if', 'else', 'match', 'loop', 'while', 'return', 'break', 'continue', 'use', 'mod', 'crate', 'super', 'self', 'Self', 'async', 'await', 'move', 'ref', 'where', 'type', 'unsafe', 'extern', 'true', 'false', 'Some', 'None', 'Ok', 'Err']),
  py: new Set(['def', 'class', 'return', 'if', 'elif', 'else', 'for', 'while', 'break', 'continue', 'import', 'from', 'as', 'try', 'except', 'finally', 'raise', 'with', 'yield', 'lambda', 'pass', 'in', 'is', 'not', 'and', 'or', 'True', 'False', 'None', 'async', 'await', 'global', 'nonlocal']),
  sql: new Set(['SELECT', 'FROM', 'WHERE', 'INSERT', 'INTO', 'VALUES', 'UPDATE', 'SET', 'DELETE', 'CREATE', 'TABLE', 'INDEX', 'DROP', 'ALTER', 'JOIN', 'LEFT', 'RIGHT', 'INNER', 'OUTER', 'ON', 'AS', 'ORDER', 'BY', 'GROUP', 'HAVING', 'LIMIT', 'OFFSET', 'AND', 'OR', 'NOT', 'NULL', 'IS', 'IN', 'DISTINCT', 'PRIMARY', 'KEY', 'DEFAULT', 'CASE', 'WHEN', 'THEN', 'ELSE', 'END', 'UNION', 'ALL', 'EXISTS']),
};

export function tokenizeLine(line: string, language: string): Token[] {
  const lang = language.toLowerCase();
  if (!line) return [];

  if (lang === 'json') {
    const tokens: Token[] = [];
    const re = /("(?:\\.|[^"\\])*")(\s*:)?|\b(true|false|null)\b|-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?/g;
    let last = 0, m: RegExpExecArray | null;
    while ((m = re.exec(line)) !== null) {
      if (m.index > last) tokens.push(['plain', line.slice(last, m.index)]);
      if (m[1]) {
        tokens.push([m[2] ? 'key' : 'str', m[1]]);
        if (m[2]) tokens.push(['plain', m[2]]);
      } else if (m[3]) {
        tokens.push(['kw', m[3]]);
      } else {
        tokens.push(['num', m[0]]);
      }
      last = re.lastIndex;
    }
    if (last < line.length) tokens.push(['plain', line.slice(last)]);
    return tokens;
  }

  if (lang === 'html' || lang === 'htm' || lang === 'xml') {
    const tokens: Token[] = [];
    const re = /<!--[\s\S]*?-->|<\/?[A-Za-z][\w:-]*|\/>|>|([A-Za-z_:][\w:.-]*)(\s*=\s*)("(?:[^"]*)"|'(?:[^']*)')/g;
    let last = 0, m: RegExpExecArray | null;
    while ((m = re.exec(line)) !== null) {
      if (m.index > last) tokens.push(['plain', line.slice(last, m.index)]);
      if (m[0].startsWith('<!--')) tokens.push(['com', m[0]]);
      else if (m[1]) {
        tokens.push(['key', m[1]]);
        tokens.push(['plain', m[2]]);
        tokens.push(['str', m[3]]);
      } else {
        tokens.push(['tag', m[0]]);
      }
      last = re.lastIndex;
    }
    if (last < line.length) tokens.push(['plain', line.slice(last)]);
    return tokens;
  }

  if (lang === 'yaml' || lang === 'yml' || lang === 'toml' || lang === 'ini') {
    const tokens: Token[] = [];
    const trimmed = line.trimStart();
    if (trimmed.startsWith('#') || (lang === 'ini' && trimmed.startsWith(';'))) {
      return [['com', line]];
    }
    if ((lang === 'toml' || lang === 'ini') && trimmed.startsWith('[')) {
      return [['tag', line]];
    }
    const sep = lang === 'yaml' || lang === 'yml' ? /^(\s*-?\s*)([\w.-]+)(\s*:\s*)(.*)$/ : /^(\s*)([\w.-]+)(\s*=\s*)(.*)$/;
    const match = sep.exec(line);
    if (match) {
      if (match[1]) tokens.push(['plain', match[1]]);
      tokens.push(['key', match[2]]);
      tokens.push(['plain', match[3]]);
      const val = match[4];
      if (/^(true|false|null|yes|no)$/i.test(val.trim())) tokens.push(['kw', val]);
      else if (/^-?\d+(?:\.\d+)?$/.test(val.trim())) tokens.push(['num', val]);
      else if (/^["']/.test(val.trim())) tokens.push(['str', val]);
      else tokens.push(['plain', val]);
      return tokens;
    }
    return [['plain', line]];
  }

  if (lang === 'css') {
    const tokens: Token[] = [];
    const re = /\/\*[\s\S]*?\*\/|("(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*')|(#[0-9a-fA-F]{3,8}\b)|(\b\d+(?:\.\d+)?(?:px|rem|em|%|vh|vw|s|ms|deg)?\b)|(@[\w-]+)|(--[\w-]+)|([\w-]+)(?=\s*:)/g;
    let last = 0, m: RegExpExecArray | null;
    while ((m = re.exec(line)) !== null) {
      if (m.index > last) tokens.push(['plain', line.slice(last, m.index)]);
      if (m[0].startsWith('/*')) tokens.push(['com', m[0]]);
      else if (m[1]) tokens.push(['str', m[1]]);
      else if (m[2] || m[3]) tokens.push(['num', m[0]]);
      else if (m[4]) tokens.push(['kw', m[4]]);
      else if (m[5] || m[6]) tokens.push(['key', m[0]]);
      last = re.lastIndex;
    }
    if (last < line.length) tokens.push(['plain', line.slice(last)]);
    return tokens;
  }

  // JS / TS / Rust / Python / SQL
  const key = lang === 'py' ? 'py' : lang === 'rs' ? 'rs' : lang === 'sql' ? 'sql' : 'js';
  const kwSet = KEYWORDS[key];
  const isSql = key === 'sql';
  const commentRe = key === 'py' ? '#.*$' : key === 'sql' ? '--.*$' : '\\/\\/.*$|\\/\\*[\\s\\S]*?\\*\\/';
  const re = new RegExp(`(${commentRe})|("(?:\\\\.|[^"\\\\])*"|'(?:\\\\.|[^'\\\\])*'|\`(?:\\\\.|[^\`\\\\])*\`)|\\b(0x[0-9a-fA-F_]+|\\d+(?:\\.\\d+)?)\\b|\\b([A-Za-z_][\\w]*)\\b`, 'g');
  const tokens: Token[] = [];
  let last = 0, m: RegExpExecArray | null;
  while ((m = re.exec(line)) !== null) {
    if (m.index > last) tokens.push(['plain', line.slice(last, m.index)]);
    if (m[1]) tokens.push(['com', m[1]]);
    else if (m[2]) tokens.push(['str', m[2]]);
    else if (m[3]) tokens.push(['num', m[3]]);
    else if (m[4]) {
      const word = m[4];
      if (kwSet.has(isSql ? word.toUpperCase() : word)) tokens.push(['kw', word]);
      else if (/^[A-Z][A-Za-z0-9_]*$/.test(word) && !isSql) tokens.push(['type', word]);
      else tokens.push(['plain', word]);
    }
    last = re.lastIndex;
  }
  if (last < line.length) tokens.push(['plain', line.slice(last)]);
  return tokens;
}
