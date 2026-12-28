"use strict";
const fs = require("fs");
const os = require("os");
const path = require("path");
const Module = require("module");
const { spawnSync } = require("child_process");

const notices = [];
const temps = [];
process.on("exit", () => temps.forEach((tmp) => fs.rmSync(tmp, { recursive: true, force: true })));
let main;

class FakeEl {
  constructor(opts = {}) {
    this.said = [opts.text || ""];
    this.classes = new Set(String(opts.cls || "").split(/\s+/).filter(Boolean));
    this.scrollTop = 0;
  }
  createDiv(opts) { const el = new FakeEl(opts); this.said.push(el); return el; }
  createSpan(opts) { return this.createDiv(opts); }
  createEl(_tag, opts) { return this.createDiv(opts); }
  createSvg(_tag, opts) { return this.createDiv(opts); }
  appendText(text) { this.said.push(text); }
  empty() { this.said = []; }
  querySelector() { return null; }
  toggleClass(cls, on) { on ? this.classes.add(cls) : this.classes.delete(cls); }
  kids() { return this.said.filter((x) => x instanceof FakeEl); }
  find(cls) { return this.kids().flatMap((x) => (x.classes.has(cls) ? [x] : [x.find(cls)])).find(Boolean); }
  button(text) { return this.kids().map((x) => (x.said[0] === text ? x : x.button(text))).find(Boolean); }
  texts() { return this.said.flatMap((x) => (x instanceof FakeEl ? x.texts() : x)).filter(Boolean); }
}

function fakeVault(dir) {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "medha-fake-"));
  const root = path.join(tmp, "vault");
  fs.cpSync(dir, root, { recursive: true });
  fs.mkdirSync(path.join(tmp, "config", "medha"), { recursive: true });
  fs.writeFileSync(path.join(tmp, "config", "medha", "config.md"), "---\nvault: " + root + "\ndelivery:\n---\n");
  temps.push(tmp);
  const abs = (p) => path.join(root, p);
  const indexed = (p) => !p.split("/").some((part) => part.startsWith("."));
  const node = (p) => {
    if (!indexed(p) || !fs.existsSync(abs(p))) return null;
    const stat = fs.statSync(abs(p));
    if (!stat.isDirectory()) return { path: p, stat: { mtime: stat.mtimeMs } };
    return { path: p, children: fs.readdirSync(abs(p)).map((name) => node(p + "/" + name)).filter(Boolean) };
  };
  const read = async (file) => fs.readFileSync(abs(typeof file === "string" ? file : file.path), "utf8");
  return {
    root,
    env: { XDG_CONFIG_HOME: path.join(tmp, "config"), MEDHA_LOCK_DIR: path.join(tmp, "locks"), HOME: path.join(tmp, "home") },
    getAbstractFileByPath: node,
    cachedRead: read,
    read,
    process: async (file, change) => {
      const next = change(await read(file));
      fs.writeFileSync(abs(file.path), next);
      return next;
    },
    adapter: {
      exists: async (p) => fs.existsSync(abs(p)),
      read,
      list: async (p) => {
        const entries = fs.readdirSync(abs(p), { withFileTypes: true });
        const named = (want) => entries.filter((e) => e.isDirectory() === want).map((e) => p + "/" + e.name);
        return { files: named(false), folders: named(true) };
      },
    },
  };
}

function medha(args, vault) {
  const bin = process.env.MEDHA_BIN || path.join(__dirname, "..", "..", "target", "release", "medha");
  const env = Object.assign({}, process.env, vault ? vault.env : {});
  for (const name of ["MEDHA_VAULT", "MEDHA_REPO", "MEDHA_PROJECT", "MDN_NOW"]) delete env[name];
  const run = spawnSync(bin, args, { encoding: "utf8", env });
  return { status: run.status, stdout: run.stdout, stderr: run.stderr };
}

function loadPlugin() {
  if (main) return main;
  const load = Module._load;
  Module._load = function (request, ...rest) {
    if (request !== "obsidian") return load.call(this, request, ...rest);
    class Notice { constructor(text) { notices.push(text); } }
    return { Plugin: class {}, ItemView: class {}, PluginSettingTab: class {}, Setting: class {}, Modal: class {}, Notice, addIcon() {}, setIcon() {} };
  };
  main = require("../main.js");
  return main;
}

function boardView(vault, settings = {}) {
  const main = loadPlugin();
  const opened = [];
  const plugin = Object.create(main.default.prototype);
  plugin.settings = Object.assign({ root: "medha", owner: "all", tab: "backlog", project: "all" }, settings);
  plugin.app = { vault, workspace: { getLeaf: () => ({ openFile: async (file, state) => opened.push({ file, state }) }) } };
  const view = Object.create(main.BoardView.prototype);
  Object.assign(view, { plugin, app: plugin.app, contentEl: new FakeEl(), projects: [], expanded: new Set(), query: "", error: "", failed: [] });
  return { view, opened, main };
}

function suite() {
  const queue = [];
  return {
    t: (name, fn) => queue.push([name, fn]),
    finish: async (label) => {
      for (const [name, fn] of queue) {
        await fn();
        console.log("ok   " + name);
      }
      console.log(label + " (" + queue.length + ")");
    },
  };
}

module.exports = { FakeEl, fakeVault, medha, boardView, loadPlugin, suite, notices };
