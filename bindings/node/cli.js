#!/usr/bin/env node
const path = require('node:path');
const bin = path.join(__dirname, 'bin', process.platform === 'win32' ? 'unrender.exe' : 'unrender');
const child = require('node:child_process').spawnSync(bin, process.argv.slice(2), {stdio:'inherit'});
if (child.error) throw child.error;
process.exitCode = child.status ?? 1;
