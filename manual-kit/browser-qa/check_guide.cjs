// Exercise unchanged delivered HTML in installed Windows Edge.
// Fixture observations below are document QA, never a user Pianino test.
const assert = require('node:assert/strict');
const fs = require('node:fs/promises');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { createHash } = require('node:crypto');

const PLAYWRIGHT_VERSION = '1.66.1';
const PINS = {
  'Pianino_Manual_Test_C3_RU.html': { bytes: 60220, sha256: '54770b19032da47cd7aa497ceda97bb22f382941559ed270481324827f9e4485' },
  'Candidate_Binding_C3.json': { bytes: 7467, sha256: '093da8f01ee4c538766c68da70c0b4466fe75974bfc0bc44fb71fe5151823d7d' },
};
const PRODUCT = { commit: '31200a25d22203023a32f539ea68419c6e5d81ca', tree: '8bb83dbea3c6a5fe9ece1523e028b48d42d44fab' };
const PORTABLE_SHA = '58d5190eab0e39e6cbe043fba8dc287965737496e5cab6b4b2cbc2362272cf7e';
const CASES = ['launch', 'dialogs', 'playback', 'queue', 'manual_no_mp3', 'manual_focus',
  'report', 'import', 'midi_auto', 'vocal_auto', 'vocal_manual', 'close'];
const OBSERVATION = 'Document QA fixture only: no Pianino session was performed.';
const ENVIRONMENT = 'Windows Edge document QA fixture; not user manual observations.';
const ROOT = path.resolve(__dirname, '../..');
const SOURCES = ['.github/workflows/pianino-manual-guide-browser.yml',
  'manual-kit/browser-qa/check_guide.cjs', ...Object.keys(PINS).map(name => 'manual-kit/browser-qa/fixtures/' + name)];
const digest = raw => createHash('sha256').update(raw).digest('hex');
const descriptor = (file, raw) => ({ file, bytes: raw.length, sha256: digest(raw) });

async function main() {
  const [stageArg, outputArg, dependenciesArg] = process.argv.slice(2);
  assert(stageArg && outputArg && dependenciesArg, 'Supply exact fixture, new output and dependency directories');
  const stage = path.resolve(stageArg), output = path.resolve(outputArg), deps = path.resolve(dependenciesArg);
  await fs.mkdir(output, { recursive: false });
  const cases = [], pageErrors = [], remoteRequests = [], websocketRequests = [], files = [], sourceFiles = [];
  let browser;
  const state = { schema: 'pianino.manual-guide.browser-readback.v1', product: PRODUCT,
    proof_commit: process.env.GITHUB_SHA, run_id: Number(process.env.GITHUB_RUN_ID),
    run_attempt: Number(process.env.GITHUB_RUN_ATTEMPT), scope: 'document-qa-only',
    fixture_observations_only: true, document_qa_passed: false, pianino_executed: false,
    user_manual_test_performed: false, full_tz_accepted: false,
    network_scope: 'document HTTP(S) routing and page WebSocket events in both isolated contexts',
    cases, page_errors: pageErrors, remote_requests: remoteRequests, websocket_requests: websocketRequests,
    files, source_files: sourceFiles };
  const keep = async name => {
    const raw = await fs.readFile(path.join(output, name));
    files.push(descriptor(name, raw));
    return raw;
  };
  try {
    assert.equal(process.platform, 'win32', 'This proof requires actual Windows Edge');
    assert.match(state.proof_commit || '', /^[0-9a-f]{40}$/);
    assert(Number.isSafeInteger(state.run_id) && state.run_id > 0 && state.run_attempt > 0);
    for (const [name, pin] of Object.entries(PINS)) {
      const raw = await fs.readFile(path.join(stage, name));
      assert.deepEqual({ bytes: raw.length, sha256: digest(raw) }, pin, 'Unrelated delivered fixture: ' + name);
    }
    for (const file of SOURCES) {
      const raw = await fs.readFile(path.join(ROOT, file));
      sourceFiles.push(descriptor(file, raw));
      const target = path.join(output, 'sources', file);
      await fs.mkdir(path.dirname(target), { recursive: true });
      await fs.writeFile(target, raw, { flag: 'wx' });
    }
    const binding = JSON.parse(await fs.readFile(path.join(stage, 'Candidate_Binding_C3.json'), 'utf8'));
    assert.equal(binding.binding_state, 'ready_for_manual_test');
    assert.deepEqual(binding.product, PRODUCT);
    assert.equal(binding.original_portable.sha256, PORTABLE_SHA);
    assert.equal(binding.app_manifest.files.length, 15);
    assert.equal(binding.acceptance.full_tz_accepted, false);
    state.fixture_pins = PINS;
    state.portable_sha256 = PORTABLE_SHA;
    const playwrightPath = path.join(deps, 'node_modules', 'playwright');
    const pkg = JSON.parse(await fs.readFile(path.join(playwrightPath, 'package.json'), 'utf8'));
    const lockRaw = await fs.readFile(path.join(deps, 'package-lock.json'));
    const lock = JSON.parse(lockRaw);
    for (const name of ['playwright', 'playwright-core']) {
      const item = lock.packages['node_modules/' + name];
      assert.equal(item.version, PLAYWRIGHT_VERSION);
      assert.match(item.integrity, /^sha512-[A-Za-z0-9+/=]+$/);
      assert.equal(item.resolved, 'https://registry.npmjs.org/' + name + '/-/' + name + '-' + PLAYWRIGHT_VERSION + '.tgz');
    }
    assert.equal(pkg.version, PLAYWRIGHT_VERSION);
    state.playwright = { version: pkg.version, node: process.version, lock: descriptor('npm-package-lock.json', lockRaw) };
    const candidates = [process.env['PROGRAMFILES(X86)'], process.env.PROGRAMFILES].filter(Boolean)
      .map(root => path.join(root, 'Microsoft', 'Edge', 'Application', 'msedge.exe'));
    let edge;
    for (const candidate of candidates) {
      if (await fs.stat(candidate).then(s => s.isFile(), () => false)) { edge = candidate; break; }
    }
    assert(edge, 'Installed Microsoft Edge was not found; no browser download or fallback is allowed');
    state.browser = { channel: 'msedge', executable: edge, ...descriptor('msedge.exe', await fs.readFile(edge)), headless: true };
    const { chromium } = require(playwrightPath);
    browser = await chromium.launch({ channel: 'msedge', executablePath: edge, headless: true });
    state.browser.version = await browser.version();
    const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, acceptDownloads: true });
    const guard = async context => {
      for (const pattern of ['http://**/*', 'https://**/*']) {
        await context.route(pattern, route => { remoteRequests.push(route.request().url()); return route.abort(); });
      }
      context.on('page', page => {
        page.on('pageerror', error => pageErrors.push(String(error)));
        page.on('websocket', socket => websocketRequests.push(socket.url()));
      });
    };
    await guard(context);
    const page = await context.newPage();
    page.setDefaultTimeout(5000);
    const html = path.join(stage, 'Pianino_Manual_Test_C3_RU.html');
    await page.goto(pathToFileURL(html).href, { waitUntil: 'load' });
    assert.equal(await page.title(), 'Pianino — инструкция ручной проверки');
    assert.deepEqual(await page.locator('select[data-case]').evaluateAll(nodes => nodes.map(node => node.dataset.case)), CASES);
    assert.deepEqual(await page.locator('select[data-case]').evaluateAll(nodes => nodes.map(node => node.value)), Array(12).fill('not_run'));
    assert.equal(await page.locator('body').evaluate(node => node.scrollWidth <= window.innerWidth), true);
    state.browser.user_agent = await page.evaluate(() => navigator.userAgent);
    assert.match(state.browser.user_agent, /Edg\//);
    await page.screenshot({ path: path.join(output, 'guide-start.png') });
    await keep('guide-start.png');
    cases.push('fresh guide: exact title, 12 unrun fields, no horizontal overflow');

    const checkExport = (value, firstStatus, environment) => {
      assert.equal(value.schema, 'pianino.manual-user-observations.v1');
      assert.deepEqual(value.binding.product, PRODUCT);
      for (const key of ['filename', 'bytes', 'sha256', 'studio_exe_sha256']) assert.equal(value.binding.portable[key], binding.original_portable[key]);
      for (const key of ['run_id', 'run_attempt', 'result_sha256']) assert.equal(value.binding.verified_m0[key], binding.verified_m0[key]);
      assert.equal(value.full_tz_accepted, false);
      assert.equal(value.observation_scope, 'user_entered_manual_observations');
      assert.equal(value.environment, environment);
      assert.deepEqual(value.observations.map(row => row.id), CASES);
      assert.equal(value.observations[0].status, firstStatus);
      assert.equal(value.observations[0].note, OBSERVATION);
      assert(value.observations.slice(1).every(row => row.status === 'not_run' && row.note === ''));
    };
    const download = async (page, filename) => {
      const event = page.waitForEvent('download');
      await page.locator('#export-result').click();
      const item = await event;
      assert.match(item.suggestedFilename(), /^Pianino_Manual_Result_31200a25_\d{4}-\d{2}-\d{2}\.json$/);
      await item.saveAs(path.join(output, filename));
      return JSON.parse(await keep(filename));
    };
    await page.locator('#environment').fill(ENVIRONMENT);
    await page.locator('#state-launch').selectOption('blocked');
    await page.locator('#note-launch').fill(OBSERVATION);
    await page.reload({ waitUntil: 'load' });
    assert.equal(await page.locator('#state-launch').inputValue(), 'blocked');
    assert.equal(await page.locator('#note-launch').inputValue(), OBSERVATION);
    assert.equal(await page.locator('#environment').inputValue(), ENVIRONMENT);
    await page.locator('#export-result').scrollIntoViewIfNeeded();
    await page.screenshot({ path: path.join(output, 'guide-results.png') });
    await keep('guide-results.png');
    const exported = await download(page, 'browser-fixture-not-user-observations.json');
    checkExport(exported, 'blocked', ENVIRONMENT);
    cases.push('local persistence and actual download preserve exact binding and entered fixture observations');
    await page.evaluate(({ commit, old }) => {
      old.binding.portable.sha256 = '0'.repeat(64);
      localStorage.setItem('pianino-manual-observations:' + commit, JSON.stringify(old));
    }, { commit: PRODUCT.commit, old: exported });
    await page.reload({ waitUntil: 'load' });
    assert.deepEqual(await page.locator('select[data-case]').evaluateAll(nodes => nodes.map(node => node.value)), Array(12).fill('not_run'));
    assert.equal(await page.locator('#environment').inputValue(), '');
    assert.equal(await page.locator('#note-launch').inputValue(), '');
    cases.push('stored observations for another Portable are not restored');
    await context.close();

    const denied = await browser.newContext({ acceptDownloads: true });
    await guard(denied);
    await denied.addInitScript(() => {
      Object.defineProperty(window, 'localStorage', { get() { throw new Error('Document QA: storage unavailable'); } });
    });
    const second = await denied.newPage();
    second.setDefaultTimeout(5000);
    await second.goto(pathToFileURL(html).href, { waitUntil: 'load' });
    assert.match(await second.locator('#form-status').innerText(), /Локальное сохранение недоступно/);
    await second.locator('#note-launch').fill(OBSERVATION);
    const deniedExport = await download(second, 'storage-denied-fixture-not-user-observations.json');
    checkExport(deniedExport, 'not_run', '');
    cases.push('JSON download remains available when local storage is denied');
    await denied.close();
    assert.deepEqual(pageErrors, []);
    assert.deepEqual(remoteRequests, []);
    assert.deepEqual(websocketRequests, []);
    for (const source of sourceFiles) assert.deepEqual(descriptor(source.file, await fs.readFile(path.join(ROOT, source.file))), source);
    await browser.close();
    state.browser_closed = true;
    state.document_qa_passed = true;
    await fs.writeFile(path.join(output, 'readback.json'), JSON.stringify(state, null, 2) + '\n');
    console.log(JSON.stringify(state));
  } catch (error) {
    state.failure = String(error.stack || error);
    await fs.writeFile(path.join(output, 'failure.json'), JSON.stringify(state, null, 2) + '\n');
    throw error;
  } finally { if (browser?.isConnected()) await browser.close(); }
}
main().catch(error => { console.error(error); process.exitCode = 1; });
