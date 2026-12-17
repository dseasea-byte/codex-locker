import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import {
  LANGUAGE_STORAGE_KEY,
  resolveLanguage,
  systemLanguage,
  translate,
} from "../src/lib/i18n.ts";
import { ZH } from "../src/lib/i18n.zh.ts";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

function withNavigator<T>(value: unknown, run: () => T): T {
  const original = Object.getOwnPropertyDescriptor(globalThis, "navigator");
  Object.defineProperty(globalThis, "navigator", { value, configurable: true });
  try {
    return run();
  } finally {
    if (original) {
      Object.defineProperty(globalThis, "navigator", original);
    } else {
      delete (globalThis as { navigator?: unknown }).navigator;
    }
  }
}

function placeholders(text: string): string[] {
  return Array.from(new Set(Array.from(text.matchAll(/\{[a-zA-Z0-9_]+\}/g), (m) => m[0]))).sort();
}

test("English returns the source string and Chinese uses the dictionary", () => {
  assert.equal(translate("en", "Settings"), "Settings");
  assert.equal(translate("zh", "Settings"), "设置");
  assert.equal(translate("zh", "Follow system"), "跟随系统");
  assert.equal(translate("zh", "Resets in {time}"), "{time} 后重置");
});

test("Unknown keys fall back to the English source string", () => {
  assert.equal(translate("zh", "Some brand new string"), "Some brand new string");
});

test("System language follows zh/en browser preferences", () => {
  withNavigator({ languages: ["zh-CN", "en-US"], language: "zh-CN" }, () => {
    assert.equal(systemLanguage(), "zh");
  });
  withNavigator({ languages: ["en-GB"], language: "en-GB" }, () => {
    assert.equal(systemLanguage(), "en");
  });
  withNavigator({ languages: ["fr-FR", "zh-TW"], language: "fr-FR" }, () => {
    assert.equal(systemLanguage(), "zh");
  });
  withNavigator({ languages: ["fr-FR"], language: "fr-FR" }, () => {
    assert.equal(systemLanguage(), "en");
  });
});

test("Explicit preferences override the system language", () => {
  withNavigator({ languages: ["en-US"], language: "en-US" }, () => {
    assert.equal(resolveLanguage("zh"), "zh");
    assert.equal(resolveLanguage("system"), "en");
  });
  withNavigator({ languages: ["zh-CN"], language: "zh-CN" }, () => {
    assert.equal(resolveLanguage("en"), "en");
    assert.equal(resolveLanguage("system"), "zh");
  });
});

test("Every translation keeps the same placeholders as its English key", () => {
  for (const [key, value] of Object.entries(ZH)) {
    assert.deepEqual(
      placeholders(value),
      placeholders(key),
      `placeholder mismatch for ${JSON.stringify(key)} -> ${JSON.stringify(value)}`,
    );
  }
});

test("Every literal UI string passed to t()/tNow() has a Chinese translation", () => {
  const files: string[] = [];
  const walk = (dir: string) => {
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      const full = path.join(dir, entry.name);
      if (entry.isDirectory()) walk(full);
      else if (/\.(tsx?|jsx?)$/.test(entry.name) && entry.name !== "i18n.zh.ts") files.push(full);
    }
  };
  walk(path.join(root, "src"));

  const missing = new Set<string>();
  const pattern = /\b(?:t|tNow)\(\s*(?:"((?:[^"\\]|\\.)*)"|'((?:[^'\\]|\\.)*)')/g;
  for (const file of files) {
    const source = fs.readFileSync(file, "utf8");
    for (const match of source.matchAll(pattern)) {
      const key = (match[1] ?? match[2]).replace(/\\"/g, '"').replace(/\\'/g, "'");
      if (!(key in ZH)) missing.add(`${path.relative(root, file)}: ${key}`);
    }
  }
  assert.deepEqual(Array.from(missing), []);
});

test("Language preference is stored under a stable key", () => {
  assert.equal(LANGUAGE_STORAGE_KEY, "codex-locker-language");
});
