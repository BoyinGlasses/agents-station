#!/usr/bin/env node
import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { fileURLToPath, pathToFileURL } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(__dirname, '..');

function parseFromArg(argv) {
  const idx = argv.indexOf('--from');
  if (idx !== -1 && argv[idx + 1]) return path.resolve(argv[idx + 1]);
  const eq = argv.find((a) => a.startsWith('--from='));
  if (eq) return path.resolve(eq.slice('--from='.length));
  return path.resolve(repoRoot, '..', 'my-station');
}

function copyTree(src, dst) {
  if (!fs.existsSync(src)) {
    throw new Error(`Missing oracle source directory: ${src}`);
  }
  fs.mkdirSync(dst, { recursive: true });
  let count = 0;
  for (const entry of fs.readdirSync(src, { withFileTypes: true })) {
    const s = path.join(src, entry.name);
    const d = path.join(dst, entry.name);
    if (entry.isDirectory()) {
      count += copyTree(s, d);
    } else {
      fs.copyFileSync(s, d);
      count += 1;
    }
  }
  return count;
}

async function compileI18nBundles(oracleRoot, assetsRoot) {
  const i18nDst = path.join(assetsRoot, 'i18n');
  fs.mkdirSync(i18nDst, { recursive: true });

  // Remove stale JS/TS source files copied from the web oracle; native Rust reads only compiled JSON.
  for (const stale of ['locales', 'index.js', 'server.ts']) {
    const p = path.join(i18nDst, stale);
    if (fs.existsSync(p)) {
      fs.rmSync(p, { recursive: true, force: true });
    }
  }

  let compiled = 0;
  for (const lang of ['en', 'vi', 'th']) {
    const srcPath = path.join(oracleRoot, 'src', 'i18n', 'locales', lang, 'index.js');
    if (!fs.existsSync(srcPath)) {
      throw new Error(`Missing oracle locale entry: ${srcPath}`);
    }
    const mod = await import(pathToFileURL(srcPath).href);
    const outPath = path.join(i18nDst, `${lang}.json`);
    let existingStation = undefined;
    if (fs.existsSync(outPath)) {
      try {
        const prev = JSON.parse(fs.readFileSync(outPath, 'utf8'));
        if (prev && typeof prev.station === 'object' && prev.station !== null) {
          existingStation = prev.station;
        }
      } catch {
        // Ignore malformed previous file and regenerate cleanly.
      }
    }
    const merged = { ...mod.default };
    if (existingStation) {
      merged.station = existingStation;
    }
    fs.writeFileSync(outPath, JSON.stringify(merged, null, 2) + '\n', 'utf8');
    compiled += 1;
  }
  return compiled;
}

const argv = process.argv.slice(2);
const i18nOnly = argv.includes('--i18n-only');
const oracleRoot = parseFromArg(argv);
const assetsRoot = path.join(repoRoot, 'assets');

let copied = 0;
if (!i18nOnly) {
  const copies = [
    [path.join(oracleRoot, 'public', 'assets', 'brands'), path.join(assetsRoot, 'brands')],
    [path.join(oracleRoot, 'public', 'assets', 'thumbs'), path.join(assetsRoot, 'thumbs')],
    [path.join(oracleRoot, 'public', 'assets', 'vehicles'), path.join(assetsRoot, 'vehicles')],
  ];
  for (const [src, dst] of copies) {
    copied += copyTree(src, dst);
  }
}

const compiledLocales = await compileI18nBundles(oracleRoot, assetsRoot);

if (!i18nOnly) {
  const srcFonts = path.join(oracleRoot, 'src', 'styles', 'fonts');
  const dstFonts = path.join(assetsRoot, 'fonts');
  execFileSync(
    'cargo',
    ['run', '-p', 'station-ui', '--features', 'woff2-tool', '--bin', 'woff2_to_ttf', '--', srcFonts, dstFonts],
    { cwd: repoRoot, stdio: 'inherit' },
  );

  const ttfList = fs
    .readdirSync(dstFonts)
    .filter((f) => f.endsWith('.ttf'))
    .sort();

  const manifest = {
    source: oracleRoot,
    fonts: ttfList,
    copiedFiles: copied,
    compiledLocales,
  };
  fs.writeFileSync(
    path.join(dstFonts, 'manifest.json'),
    JSON.stringify(manifest, null, 2) + '\n',
  );
  console.log(
    `Synced ${copied} assets, compiled ${compiledLocales} i18n JSON bundles, and ${ttfList.length} TTF fonts.`,
  );
} else {
  console.log(`Compiled ${compiledLocales} i18n JSON bundles cleanly.`);
}
