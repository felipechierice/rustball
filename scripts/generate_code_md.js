#!/usr/bin/env node

const fs = require("fs");
const path = require("path");

const scriptsDir = __dirname;
const rootDir = path.resolve(scriptsDir, "..");
const outFile = path.join(scriptsDir, "code.md");
const skipDirs = new Set([".git", "target", "node_modules"]);

function listRsFiles(dir, acc = []) {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    if (entry.isDirectory()) {
      if (!skipDirs.has(entry.name)) listRsFiles(path.join(dir, entry.name), acc);
      continue;
    }
    if (entry.isFile() && entry.name.endsWith(".rs")) acc.push(path.join(dir, entry.name));
  }
  return acc;
}

function stripComments(code) {
  let out = "";
  let i = 0;

  const readRawString = (start) => {
    let j = start;
    let prefix = "";
    if (code[j] === "b" && code[j + 1] === "r") {
      prefix = "br";
      j += 2;
    } else if (code[j] === "r") {
      prefix = "r";
      j += 1;
    } else {
      return null;
    }

    let hashes = 0;
    while (code[j] === "#") {
      hashes++;
      j++;
    }
    if (code[j] !== '"') return null;

    const close = '"' + "#".repeat(hashes);
    let k = j + 1;
    while (k < code.length) {
      if (code.startsWith(close, k)) {
        k += close.length;
        return { text: code.slice(start, k), end: k, prefix };
      }
      k++;
    }
    return { text: code.slice(start), end: code.length, prefix };
  };

  while (i < code.length) {
    const ch = code[i];
    const next = code[i + 1];

    const raw = readRawString(i);
    if (raw) {
      out += raw.text;
      i = raw.end;
      continue;
    }

    if ((ch === "b" && next === '"') || ch === '"') {
      const start = i;
      i += ch === "b" ? 2 : 1;
      while (i < code.length) {
        if (code[i] === "\\") {
          i += 2;
          continue;
        }
        if (code[i] === '"') {
          i++;
          break;
        }
        i++;
      }
      out += code.slice(start, i);
      continue;
    }

    if (ch === "/" && next === "/") {
      i += 2;
      while (i < code.length && code[i] !== "\n") i++;
      continue;
    }

    if (ch === "/" && next === "*") {
      i += 2;
      let depth = 1;
      while (i < code.length && depth > 0) {
        if (code[i] === "/" && code[i + 1] === "*") {
          depth++;
          i += 2;
        } else if (code[i] === "*" && code[i + 1] === "/") {
          depth--;
          i += 2;
        } else {
          i++;
        }
      }
      continue;
    }

    out += ch;
    i++;
  }

  return out;
}

function compactRust(code) {
  const noComments = stripComments(code)
    .replace(/\r\n/g, "\n")
    .split("\n")
    .map((line) => line.replace(/[ \t]+$/g, ""));

  const compact = [];
  let prevBlank = false;
  for (const line of noComments) {
    const blank = line.trim().length === 0;
    if (blank) {
      if (!prevBlank) compact.push("");
      prevBlank = true;
    } else {
      compact.push(line);
      prevBlank = false;
    }
  }

  while (compact.length && compact[0] === "") compact.shift();
  while (compact.length && compact[compact.length - 1] === "") compact.pop();

  return compact.join("\n");
}

function rel(p) {
  return path.relative(rootDir, p).split(path.sep).join("/");
}

// Parse argumentos da linha de comando
let files;
const filesArg = process.argv.find(arg => arg.startsWith('--files='));

if (filesArg) {
  // Usar lista de arquivos especificada
  const fileList = filesArg.substring('--files='.length).split(',');
  files = fileList.map(f => path.resolve(rootDir, f.trim()));
  
  // Verificar se todos os arquivos existem
  for (const file of files) {
    if (!fs.existsSync(file)) {
      console.error(`Erro: arquivo não encontrado: ${file}`);
      process.exit(1);
    }
  }
  
  files.sort((a, b) => rel(a).localeCompare(rel(b)));
} else {
  // Usar todos os arquivos .rs do projeto
  files = listRsFiles(rootDir).sort((a, b) => rel(a).localeCompare(rel(b)));
}

const blocks = [
  "# Rust code snapshot",
  "",
  `Gerado em: ${new Date().toISOString()}`,
  "",
];

for (const file of files) {
  const source = fs.readFileSync(file, "utf8");
  const compact = compactRust(source);
  blocks.push(`## ${rel(file)}`, "", "```rust", compact, "```", "");
}

fs.writeFileSync(outFile, blocks.join("\n"), "utf8");
console.log(`Arquivo gerado: ${path.relative(rootDir, outFile)}`);
