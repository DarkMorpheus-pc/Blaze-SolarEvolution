import test from 'node:test';
import assert from 'node:assert/strict';
import {
  createBtrfsSnapshot,
  createInitialPortadoraState,
  filterApplications,
  getMaxPerformanceResources,
  installMacPackage,
  remediateDoctorCheck,
  transitionVmState,
  validateAdminPassword,
  validateAndSaveResources,
} from './portadoraLogic';

test('initial state matches all 4 screenshot metrics and 15 macOS apps', () => {
  const state = createInitialPortadoraState();
  assert.equal(state.vmState, 'running');
  assert.equal(state.apps.length, 15);
  assert.equal(state.webdavMappings.length, 4);
  assert.equal(state.doctorChecks.length, 9);
  const warnings = state.doctorChecks.filter((c) => c.severity === 'warn');
  assert.equal(warnings.length, 1);
  assert.equal(warnings[0].id, 'lru_gen');
});

test('VM lifecycle transitions update state and RSS accurately', () => {
  let state = createInitialPortadoraState();
  state = transitionVmState(state, 'pause');
  assert.equal(state.vmState, 'paused');

  state = transitionVmState(state, 'resume');
  assert.equal(state.vmState, 'running');

  state = transitionVmState(state, 'stop');
  assert.equal(state.vmState, 'stopped');
  assert.equal(state.rssMib, 0);
  assert.equal(state.apps.every((a) => !a.isRunning), true);

  state = transitionVmState(state, 'start');
  assert.equal(state.vmState, 'running');
  assert.ok(state.rssMib > 0);
});

test('resource validation enforces valid vCPU and RAM bounds and Max Performance preset works', () => {
  const state = createInitialPortadoraState();
  const badCpu = validateAndSaveResources(state, {
    ...state.resources,
    vcpu: 1,
  });
  assert.equal(badCpu.ok, false);

  const maxPerf = getMaxPerformanceResources(state.resources);
  assert.equal(maxPerf.vcpu, 16);
  assert.equal(maxPerf.ramMib, 16384);

  const valid = validateAndSaveResources(state, maxPerf);
  assert.equal(valid.ok, true);
  if (valid.ok) {
    assert.equal(valid.nextState.resources.vcpu, 16);
    assert.equal(valid.nextState.resources.ramMib, 16384);
  }
});

test('admin password validation rejects empty or short values', () => {
  assert.equal(validateAdminPassword('   ').ok, false);
  assert.equal(validateAdminPassword('12345').ok, false);
  assert.equal(validateAdminPassword('tahoe-rootless-2026').ok, true);
});

test('application search, category filtering, and .dmg/.pkg/.zip install work properly', () => {
  const state = createInitialPortadoraState();
  const xcodeOnly = filterApplications(state.apps, 'xcode', 'all');
  assert.equal(xcodeOnly.length, 1);
  assert.equal(xcodeOnly[0].bundleId, 'com.apple.dt.Xcode');

  const badExt = installMacPackage(state, 'Blender.exe');
  assert.equal(badExt.ok, false);

  const installed = installMacPackage(state, 'Blender.dmg');
  assert.equal(installed.ok, true);
  if (installed.ok) {
    assert.equal(installed.nextState.apps.length, 16);
    assert.equal(installed.nextState.apps[0].name, 'Blender');
  }
});

test('Btrfs CoW snapshot validates label syntax and prevents duplicates', () => {
  const state = createInitialPortadoraState();
  assert.equal(createBtrfsSnapshot(state, '', '2026-12-20 14:00').ok, false);
  assert.equal(createBtrfsSnapshot(state, 'boşluk var', '2026-12-20 14:00').ok, false);

  const created = createBtrfsSnapshot(state, 'xcode-oncesi', '2026-12-20 14:00');
  assert.equal(created.ok, true);
  if (created.ok) {
    assert.equal(created.nextState.snapshots[0].label, 'xcode-oncesi');
    const duplicate = createBtrfsSnapshot(
      created.nextState,
      'xcode-oncesi',
      '2026-12-20 14:05'
    );
    assert.equal(duplicate.ok, false);
  }
});

test('Doctor lru_gen remediation resolves warning to pass', () => {
  const state = createInitialPortadoraState();
  const fixed = remediateDoctorCheck(state, 'lru_gen');
  const check = fixed.doctorChecks.find((c) => c.id === 'lru_gen');
  assert.equal(check?.severity, 'pass');
});

test('English locale returns English status messages and validation errors', () => {
  const state = createInitialPortadoraState();
  const pausedEn = transitionVmState(state, 'pause', 'en');
  assert.match(pausedEn.statusMessage, /paused/i);

  const badPassEn = validateAdminPassword('123', 'en');
  assert.equal(badPassEn.ok, false);
  assert.match(badPassEn.error || '', /at least 6 characters/i);

  const badPkgEn = installMacPackage(state, 'bad.exe', 'en');
  assert.equal(badPkgEn.ok, false);
  assert.match(badPkgEn.error || '', /Only \.dmg, \.pkg, or \.zip/i);
});

