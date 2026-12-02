import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const REPO_ROOT = path.resolve(__dirname, '../..');

const require = createRequire(import.meta.url);
const { chromium } = require('@playwright/test');

const BASE_URL = process.env.OUFM_URL || 'http://127.0.0.1:8080';
const DEMO_PASSWORD = process.env.OUFM_DEMO_PASSWORD || 'BKSpace@2026';
const XLSX_PATH = process.env.OUFM_TKB_XLSX || path.resolve(REPO_ROOT, '../TKB20261-FULL.xlsx');
const UI_FIGURES_DIR =
  process.env.OUFM_UI_FIGURES_DIR || path.join(REPO_ROOT, 'academic', 'figures', 'ui');
const REPORT_PATH =
  process.env.OUFM_E2E_REPORT || path.join(REPO_ROOT, 'academic', 'data', 'e2e_v4_results.json');
const SEED_PATH = process.env.OUFM_SEED_JSON || path.join(REPO_ROOT, 'data', 'hust_seed.json');

fs.mkdirSync(UI_FIGURES_DIR, { recursive: true });
fs.mkdirSync(path.dirname(REPORT_PATH), { recursive: true });

const BANNED_PICKER_RE =
  /Chuyển nhanh|Demo accounts|Tài khoản dùng thử|Quick sign in|Quick role switch|Đăng nhập nhanh/i;

// Strictly banned Vietnamese chrome & institutional abbreviations in EN mode + legacy brand check
const EN_BANNED_PHRASES = [
  'Ban QLTN',
  'Ban CSVC',
  'Ban Đào tạo',
  'Ban CTSV',
  'Đoàn Thanh niên',
  'Hội Sinh viên',
  'Tổ Bảo vệ',
  'Thư viện Tạ Quang Bửu',
  'Thư viện TQB',
  'Cổng ',
  'Tòa nhà',
  'Phòng học',
  'Phòng thí nghiệm',
  'Phòng ',
  'Còn trống',
  'Đang có lớp',
  'Đang sử dụng',
  'Trống một phần',
  'Đang bảo trì',
  'Mượn phòng',
  'Báo hỏng',
  'Xem lịch',
  'Chờ duyệt',
  'Đã duyệt',
  'Phân quyền',
  'Nhật ký',
  'Học kỳ',
  'Kíp học',
  'Tất cả',
  'Làm mới',
  'Đăng nhập',
  'Đăng xuất',
  'Quản trị',
  'Giảng đường',
  'phút đi bộ',
  'Cùng tòa',
  'Tự động duyệt',
  'Đơn vị quản lý',
  'Câu lạc bộ',
  'Lịch trực',
  'Xác minh',
  'Cấp quyền',
  'Thu hồi',
  'Không thể',
  'Vui lòng',
  'Chưa có',
  'Không có',
  'Trạng thái',
  'Thao tác',
  'Loại phòng',
  'Tầng ',
  'Cánh ',
  'Sức chứa',
  'Thiết bị',
  'Học bù',
  'Cơ sở vật chất',
  'Đại học Bách khoa',
];

const VI_DIACRITIC_RE =
  /[àáảãạăằắẳẵặâầấẩẫậèéẻẽẹêềếểễệìíỉĩịòóỏõọôồốổỗộơờớởỡợùúủũụưừứửữựỳýỷỹỵđÀÁẢÃẠĂẰẮẲẴẶÂẦẤẨẪẬÈÉẺẼẸÊỀẾỂỄỆÌÍỈĨỊÒÓỎÕỌÔỒỐỔỖỘƠỜỚỞỠỢÙÚỦŨỤƯỪỨỬỮỰỲÝỶỸỴĐ]/;

const BANNED_BRAND_RE = /\bBKSpace\b/gi;
const BANNED_PARTIAL_RE = /free_partial|Partially free|Trống một phần/gi;
const BANNED_SAFETY_RE = /safety\s*briefing|an\s*toàn\s*(phòng\s*lab|thí\s*nghiệm)|tập\s*huấn\s*an\s*toàn/gi;

const report = {
  suite: 'oufm_playwright_e2e_v4',
  baseUrl: BASE_URL,
  startedAt: new Date().toISOString(),
  checks: [],
  consoleErrors: [],
  pageErrors: [],
  httpErrors: [],
  cspViolations: [],
  externalRequests: [],
  enPurityFindings: [],
  screenshots: [],
};

function record(name, pass, detail = '') {
  const entry = { name, pass: Boolean(pass), detail };
  report.checks.push(entry);
  console.log(`[${pass ? 'PASS' : 'FAIL'}] ${name}${detail ? ` — ${detail}` : ''}`);
}

function attachListeners(page, tag) {
  page.on('console', (msg) => {
    const text = msg.text();
    if (/Content Security Policy|CSP/i.test(text)) {
      report.cspViolations.push({ tag, type: msg.type(), text });
    }
    if (msg.type() === 'error') {
      report.consoleErrors.push({ tag, text, location: msg.location() });
    }
  });
  page.on('pageerror', (err) => {
    report.pageErrors.push({ tag, message: err.message });
  });
  page.on('request', (req) => {
    const url = req.url();
    if (
      !url.startsWith(BASE_URL) &&
      !url.startsWith('data:') &&
      !url.startsWith('blob:') &&
      !url.startsWith('about:')
    ) {
      report.externalRequests.push({ tag, method: req.method(), url });
    }
  });
  page.on('response', (resp) => {
    const status = resp.status();
    if (status >= 400) {
      report.httpErrors.push({
        tag,
        method: resp.request().method(),
        status,
        url: resp.url(),
      });
    }
  });
}

async function dismissToasts(page) {
  await page.evaluate(() => {
    document
      .querySelectorAll(
        'button[aria-label="Đóng thông báo"], button[aria-label="Close notification"], [role="status"] button'
      )
      .forEach((b) => b.click());
  });
  await page.waitForTimeout(200);
}

async function captureShot(page, filename, opts = {}) {
  if (!opts.keepToasts) {
    await dismissToasts(page);
  }
  const fullPath = path.join(UI_FIGURES_DIR, filename);
  await page.screenshot({ path: fullPath, fullPage: Boolean(opts.fullPage) });
  report.screenshots.push({ filename, path: fullPath });
  console.log(`[SHOT] ${filename}`);
  return fullPath;
}

async function setLandingLocale(page, lang) {
  const btn = page
    .locator('.oufm-hero-lang-group')
    .getByRole('button', { name: new RegExp(`^${lang}$`, 'i') });
  await btn.waitFor({ state: 'visible', timeout: 8000 });
  if ((await btn.getAttribute('aria-pressed')) !== 'true') {
    await btn.click();
    await page.waitForTimeout(250);
  }
}

async function setHeaderLocale(page, lang) {
  const btn = page
    .locator('.hust-lang-switch')
    .getByRole('button', { name: new RegExp(`^${lang}$`, 'i') });
  await btn.waitFor({ state: 'visible', timeout: 8000 });
  if ((await btn.getAttribute('aria-pressed')) !== 'true') {
    await btn.click();
    await page.waitForTimeout(300);
  }
}

async function loginWithCredentials(page, email, password = DEMO_PASSWORD, opts = {}) {
  const loginTrigger = page.locator('[data-testid="landing-login-btn"]');
  await loginTrigger.waitFor({ state: 'visible', timeout: 10000 });
  await loginTrigger.click();
  const emailInput = page.locator('[data-testid="login-email"]');
  const passInput = page.locator('[data-testid="login-password"]');
  const submitBtn = page.locator('[data-testid="login-submit"]');
  await emailInput.waitFor({ state: 'visible', timeout: 6000 });

  if (opts.verifyNoDemoPicker) {
    const loginModalCheck = await page.evaluate(() => {
      const dlg = document.querySelector('dialog[open]');
      const text = dlg ? dlg.innerText || '' : '';
      const toggleCount = document.querySelectorAll('[data-testid="demo-accounts-toggle"]').length;
      return {
        open: Boolean(dlg),
        toggleCount,
        textPreview: text.slice(0, 260),
      };
    });
    const pickerMatch = loginModalCheck.textPreview.match(BANNED_PICKER_RE);
    record(
      'Auth [Login Modal Hygiene]: ZERO quick-switch or demo-account picker rendered',
      loginModalCheck.open && loginModalCheck.toggleCount === 0 && !pickerMatch,
      `toggleCount=${loginModalCheck.toggleCount} pickerMatch=${pickerMatch ? pickerMatch[0] : 'none'}`
    );
  }

  await emailInput.fill(email);
  await passInput.fill(password);

  const respPromise = page.waitForResponse(
    (r) => r.url().includes('/api/v1/auth/login') && r.request().method() === 'POST',
    { timeout: 12000 }
  );
  await submitBtn.click();
  const resp = await respPromise;
  const session = await resp.json().catch(() => null);
  await page.locator('#main-header').waitFor({ state: 'visible', timeout: 12000 });
  await page.waitForLoadState('networkidle').catch(() => {});
  await page.waitForTimeout(350);
  return { status: resp.status(), session };
}

async function logoutViaUI(page) {
  const logoutBtn = page.locator('[data-testid="logout-btn"]');
  await logoutBtn.waitFor({ state: 'visible', timeout: 8000 });
  const respPromise = page.waitForResponse(
    (r) => r.url().includes('/api/v1/auth/logout') && r.request().method() === 'POST',
    { timeout: 10000 }
  );
  await logoutBtn.click();
  const resp = await respPromise;
  await page.locator('[data-testid="landing-login-btn"]').waitFor({ state: 'visible', timeout: 10000 });
  await page.waitForTimeout(250);
  return resp.status();
}

async function clickNavTab(page, nameRegex) {
  const nav = page.locator('#main-header nav');
  const btn = nav.getByRole('button', { name: nameRegex }).first();
  await btn.waitFor({ state: 'visible', timeout: 8000 });
  await btn.click();
  await page.waitForLoadState('networkidle').catch(() => {});
  await page.waitForTimeout(350);
}

async function getNavTabLabels(page) {
  return page.evaluate(() =>
    Array.from(document.querySelectorAll('#main-header nav button')).map((b) =>
      (b.textContent || '').trim()
    )
  );
}

/**
 * STRICT PURE ENGLISH AUDIT in EN mode.
 * Flags:
 *  1) Any banned Vietnamese UI/organizational phrase or legacy brand string.
 *  2) Any line containing Vietnamese diacritics (separating proper person names and HUST course titles
 *     from UI chrome/domain data so real Vietnamese leaks are never hidden).
 */
async function auditEnglishPurity(page, screenName, knownProperNames = []) {
  const snapshot = await page.evaluate(() => {
    const bodyText = document.body.innerText || '';
    const optionTexts = Array.from(document.querySelectorAll('option'))
      .map((o) => (o.textContent || '').trim())
      .filter(Boolean);
    const placeholderTexts = Array.from(document.querySelectorAll('input[placeholder], textarea[placeholder]'))
      .map((el) => (el.getAttribute('placeholder') || '').trim())
      .filter(Boolean);
    return { bodyText, optionTexts, placeholderTexts };
  });

  const allLines = [
    ...snapshot.bodyText.split(/\r?\n/).map((s) => s.trim()).filter(Boolean),
    ...snapshot.optionTexts.map((o) => `[option] ${o}`),
    ...snapshot.placeholderTexts.map((p) => `[placeholder] ${p}`),
  ];
  const fullCombined = allLines.join('\n');

  const brandHits = fullCombined.match(BANNED_BRAND_RE) || [];
  const phraseHits = [];
  for (const phrase of EN_BANNED_PHRASES) {
    const idx = fullCombined.indexOf(phrase);
    if (idx !== -1) {
      const snippet = fullCombined.slice(Math.max(0, idx - 25), idx + phrase.length + 25).replace(/\n/g, ' | ');
      phraseHits.push({ phrase, snippet });
    }
  }

  // Scan every line for Vietnamese diacritics
  const diacriticLines = [];
  const properNameSet = new Set(knownProperNames.filter(Boolean));
  // Match HUST course code prefix pattern (e.g. "IT3011 - ..." or "MI1111 - ...")
  const courseCodeLineRe = /^[A-Z]{2,4}\d{3,4}[A-Z]?\s*[·\-–]/;
  // Common Vietnamese academic title + proper name pattern (2-5 capitalized words)
  const vietNameOnlyRe = /^(?:(?:GS\.|PGS\.|TS\.|ThS\.|KS\.|CN\.)\s*)*[A-ZÀ-Ỹ][a-zà-ỹ]+(?:\s+[A-ZÀ-Ỹ][a-zà-ỹ]+){1,4}(?:\s*\([^)]+\))?$/;

  for (const line of allLines) {
    if (!VI_DIACRITIC_RE.test(line)) continue;
    let classification = 'leaked_vietnamese';
    if (properNameSet.has(line) || vietNameOnlyRe.test(line)) {
      classification = 'proper_person_name';
    } else if (courseCodeLineRe.test(line)) {
      classification = 'hust_course_title';
    } else {
      // Check if line only contains a known user name plus ASCII metadata
      let stripped = line;
      for (const pn of properNameSet) {
        stripped = stripped.split(pn).join('');
      }
      if (!VI_DIACRITIC_RE.test(stripped)) {
        classification = 'proper_person_name_with_meta';
      }
    }
    diacriticLines.push({ classification, line: line.slice(0, 160) });
  }

  const leakedNonExempt = diacriticLines.filter((d) => d.classification === 'leaked_vietnamese');
  const finding = {
    screen: screenName,
    brandHitsCount: brandHits.length,
    bannedPhraseHits: phraseHits,
    leakedVietnameseLines: leakedNonExempt,
    exemptDiacriticLinesCount: diacriticLines.length - leakedNonExempt.length,
    exemptSample: diacriticLines.filter((d) => d.classification !== 'leaked_vietnamese').slice(0, 5),
  };
  report.enPurityFindings.push(finding);

  const clean = brandHits.length === 0 && phraseHits.length === 0 && leakedNonExempt.length === 0;
  record(
    `EN Strict Purity [${screenName}]`,
    clean,
    clean
      ? `0 banned phrases, 0 legacy brand hits, 0 leaked VI lines (${finding.exemptDiacriticLinesCount} exempt proper names/courses)`
      : `brandHits=${brandHits.length}, phraseHits=${JSON.stringify(phraseHits.slice(0, 6))}, leakedVI=${JSON.stringify(leakedNonExempt.slice(0, 8))}`
  );
  return finding;
}

async function run() {
  const browser = await chromium.launch({ headless: true });

  // Load synthetic user names from local seed JSON so EN audit separates proper names from UI leaks
  let knownProperNames = [];
  try {
    if (fs.existsSync(SEED_PATH)) {
      const seedData = JSON.parse(fs.readFileSync(SEED_PATH, 'utf-8'));
      knownProperNames = (seedData.demo_users || []).map((u) => u.full_name).filter(Boolean);
    }
  } catch (_) {}

  // Verify removed passwordless switcher endpoints return 404 (run via Node fetch so page httpErrors stays clean)
  try {
    const daResp = await fetch(`${BASE_URL}/api/v1/auth/demo-accounts`);
    record(
      'Auth [Removed Endpoint]: GET /api/v1/auth/demo-accounts returns 404',
      daResp.status === 404,
      `status=${daResp.status}`
    );
  } catch (err) {
    record('Auth [Removed Endpoint]: GET /api/v1/auth/demo-accounts returns 404', false, String(err));
  }

  try {
    const dsResp = await fetch(`${BASE_URL}/api/v1/auth/demo-switch`, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        Origin: BASE_URL,
      },
      body: JSON.stringify({ email: 'quantri@oufm.demo' }),
    });
    record(
      'Auth [Removed Endpoint]: POST /api/v1/auth/demo-switch returns 404',
      dsResp.status === 404,
      `status=${dsResp.status}`
    );
  } catch (err) {
    record('Auth [Removed Endpoint]: POST /api/v1/auth/demo-switch returns 404', false, String(err));
  }

  try {
    // =========================================================================
    // 1. LOGGED-OUT LANDING PAGE (VI & EN) — 1440x900
    // =========================================================================
    const context = await browser.newContext({
      viewport: { width: 1440, height: 900 },
      colorScheme: 'light',
    });
    const page = await context.newPage();
    attachListeners(page, 'desktop-1440');

    await page.goto(BASE_URL, { waitUntil: 'networkidle', timeout: 25000 });
    await page.locator('[data-testid="landing-login-btn"]').waitFor({ state: 'visible', timeout: 10000 });
    await page.waitForTimeout(400);

    // Confirm boot did NOT auto-login
    const bootLoggedOut = (await page.locator('#main-header').count()) === 0;
    record('Landing [Boot]: Does NOT auto-login on cold boot', bootLoggedOut, `mainHeaderCount=${await page.locator('#main-header').count()}`);

    // Verify Hero image & HUST crest loaded
    const landingAssets = await page.evaluate(() => {
      const hero = document.querySelector('img[src="/img/hust-campus-hero.jpg"]');
      const crest = document.querySelector('img[src="/img/hust-crest.png"]');
      return {
        heroLoaded: Boolean(hero && hero.complete && hero.naturalWidth > 800),
        heroW: hero ? hero.naturalWidth : 0,
        heroH: hero ? hero.naturalHeight : 0,
        crestLoaded: Boolean(crest && crest.complete && crest.naturalWidth > 0),
        crestW: crest ? crest.naturalWidth : 0,
        crestH: crest ? crest.naturalHeight : 0,
      };
    });
    record(
      'Landing [Assets]: Hero campus image (>800px) & official HUST crest loaded',
      landingAssets.heroLoaded && landingAssets.crestLoaded,
      JSON.stringify(landingAssets)
    );

    // Check Landing VI
    await setLandingLocale(page, 'VI');
    const landingViText = await page.evaluate(() => document.body.innerText || '');
    const viBrandHits = (landingViText.match(BANNED_BRAND_RE) || []).length;
    const viFooterOk =
      /HỆ THỐNG QUẢN LÝ CƠ SỞ VẬT CHẤT/i.test(landingViText) &&
      /ĐĂNG NHẬP/i.test(landingViText) &&
      landingViText.includes('abc@hust.edu.vn') &&
      landingViText.includes('012 345 6789') &&
      landingViText.includes('dunglt69/hust-facilities-management') &&
      landingViText.includes('Trang web phục vụ mục đích học tập, không phải trang web chính thức của Đại học Bách Khoa Hà Nội.') &&
      viBrandHits === 0;
    record(
      'Landing [VI]: Title, login CTA, footer contact/GitHub/disclaimer, zero legacy brand',
      viFooterOk,
      `legacyBrandHits=${viBrandHits}`
    );
    await captureShot(page, 'ui_09_landing_vi.png');

    // Check Landing EN
    await setLandingLocale(page, 'EN');
    const landingEnText = await page.evaluate(() => document.body.innerText || '');
    const enBrandHits = (landingEnText.match(BANNED_BRAND_RE) || []).length;
    const enFooterOk =
      /ONLINE UNIVERSITY FACILITIES MANAGEMENT/i.test(landingEnText) &&
      /LOG IN/i.test(landingEnText) &&
      landingEnText.includes('abc@hust.edu.vn') &&
      landingEnText.includes('012 345 6789') &&
      landingEnText.includes('dunglt69/hust-facilities-management') &&
      landingEnText.includes('This website is only for educational purpose, not an official website of Hanoi University of Science and Technology.') &&
      enBrandHits === 0;
    record(
      'Landing [EN]: Title, LOG IN, footer contact/GitHub/disclaimer, zero legacy brand',
      enFooterOk,
      `legacyBrandHits=${enBrandHits}`
    );
    await auditEnglishPurity(page, '01_landing_en', knownProperNames);
    await captureShot(page, 'ui_01_landing_en.png');

    // =========================================================================
    // 2. REAL ARGON2ID LOGIN (student) + MODAL & STORAGE HYGIENE + ROOMS (EN & VI)
    // =========================================================================
    const stuLogin = await loginWithCredentials(page, 'sv01@student.oufm.demo', DEMO_PASSWORD, {
      verifyNoDemoPicker: true,
    });
    if (stuLogin.session?.user?.full_name) {
      knownProperNames.push(stuLogin.session.user.full_name);
    }
    record(
      'Auth [Student Login]: Real email+password Argon2id login succeeds',
      stuLogin.status === 200 && stuLogin.session?.user?.primary_role === 'student',
      `status=${stuLogin.status} user=${stuLogin.session?.user?.full_name}`
    );

    // Open Account modal and verify it contains profile + logout ONLY (zero quick-switch picker)
    await page.locator('[data-testid="user-menu-btn"]').click();
    const acctDialog = page.locator('dialog[open]');
    await acctDialog.waitFor({ state: 'visible', timeout: 6000 });
    await page.waitForTimeout(200);
    const acctModalCheck = await page.evaluate(() => {
      const dlg = document.querySelector('dialog[open]');
      const text = dlg ? dlg.innerText || '' : '';
      const hasLogoutBtn = Boolean(dlg && dlg.querySelector('[data-testid="account-logout-btn"]'));
      return {
        open: Boolean(dlg),
        hasLogoutBtn,
        textPreview: text.slice(0, 320),
      };
    });
    const acctPickerMatch = acctModalCheck.textPreview.match(BANNED_PICKER_RE);
    record(
      'Auth [Account Modal Hygiene]: Shows profile + Logout ONLY (ZERO quick-switch picker)',
      acctModalCheck.open && acctModalCheck.hasLogoutBtn && !acctPickerMatch,
      `hasLogoutBtn=${acctModalCheck.hasLogoutBtn} pickerMatch=${acctPickerMatch ? acctPickerMatch[0] : 'none'}`
    );
    await page.keyboard.press('Escape');
    await acctDialog.waitFor({ state: 'hidden', timeout: 5000 }).catch(async () => {
      await acctDialog.getByRole('button', { name: /Close|Đóng/i }).first().click().catch(() => {});
    });
    await page.waitForTimeout(200);

    // Verify localStorage contains ONLY oufm_lang and sessionStorage is empty
    const storageCheck = await page.evaluate(() => ({
      localKeys: Object.keys(window.localStorage),
      localValues: Object.fromEntries(Object.keys(window.localStorage).map((k) => [k, window.localStorage.getItem(k)])),
      sessionKeys: Object.keys(window.sessionStorage),
    }));
    const storageClean =
      storageCheck.localKeys.every((k) => k === 'oufm_lang') &&
      storageCheck.localKeys.length <= 1 &&
      storageCheck.sessionKeys.length === 0;
    record(
      'Auth [Storage Hygiene]: localStorage contains ONLY oufm_lang (zero tokens/PII)',
      storageClean,
      JSON.stringify(storageCheck)
    );

    // Ensure EN mode and wait for Rooms table
    await setHeaderLocale(page, 'EN');
    await page.waitForSelector('table.bk-table tbody tr', { timeout: 12000 });
    await page.waitForTimeout(350);

    // Verify student nav tabs: ZERO "More", ZERO unauthorized tabs (admin/security)
    const stuNav = await getNavTabLabels(page);
    const hasMoreBtn = stuNav.some((lbl) => /^(More|Thêm)$/i.test(lbl));
    const hasUnauthorizedStuNav = stuNav.some((lbl) => /Admin|Security|Quản trị|Bảo vệ/i.test(lbl));
    record(
      'Nav [Student]: ZERO More button & ZERO Admin/Security tabs',
      !hasMoreBtn && !hasUnauthorizedStuNav && stuNav.length === 5,
      JSON.stringify(stuNav)
    );

    // Inspect Rooms (EN): binary states ONLY, term 20261 ONLY, capacities >= 60 on classrooms, ZERO Book buttons on labs
    const roomsEnCheck = await page.evaluate(async () => {
      const text = document.body.innerText || '';
      const hasPartial = /free_partial|Partially free|Trống một phần/i.test(text);
      const hasTerm20261 = /Term\s*20261/i.test(text);
      const hasTerm20252 = /20252/.test(text);
      const hasBinaryLabels = /Available|Occupied/i.test(text);

      const apiRes = await fetch('/api/v1/rooms/availability?date=2026-09-21&start_min=505&end_min=605');
      const apiData = await apiRes.json();
      const rooms = apiData.rooms || [];
      const partialApiStates = rooms.filter((r) => r.availability_state === 'free_partial').length;
      const classrooms = rooms.filter((r) => r.kind === 'classroom');
      const under60Classrooms = classrooms.filter((r) => r.effective_capacity < 60).map((r) => ({ code: r.code, cap: r.effective_capacity }));
      const bookableLabs = rooms.filter((r) => r.kind === 'lab' && r.is_bookable).map((r) => r.code);
      return {
        hasPartial,
        hasTerm20261,
        hasTerm20252,
        hasBinaryLabels,
        totalRooms: rooms.length,
        partialApiStates,
        classroomCount: classrooms.length,
        under60Classrooms,
        bookableLabs,
      };
    });
    record(
      'Rooms [EN]: Binary availability ONLY (0 free_partial), Term 20261 ONLY (0 20252)',
      !roomsEnCheck.hasPartial && roomsEnCheck.partialApiStates === 0 && roomsEnCheck.hasTerm20261 && !roomsEnCheck.hasTerm20252 && roomsEnCheck.hasBinaryLabels,
      JSON.stringify({ totalRooms: roomsEnCheck.totalRooms, partialApiStates: roomsEnCheck.partialApiStates, hasTerm20261: roomsEnCheck.hasTerm20261, hasTerm20252: roomsEnCheck.hasTerm20252 })
    );
    record(
      'Rooms [Capacities]: All classrooms have effective_capacity >= 60',
      roomsEnCheck.classroomCount > 0 && roomsEnCheck.under60Classrooms.length === 0,
      `classrooms=${roomsEnCheck.classroomCount}, under60=${JSON.stringify(roomsEnCheck.under60Classrooms.slice(0, 8))}`
    );

    await auditEnglishPurity(page, '02_rooms_en', knownProperNames);
    await captureShot(page, 'ui_02_rooms_en.png');

    // Filter labs in Rooms table and confirm zero booking buttons on any lab
    await page.locator('select[aria-label="Room type"]').selectOption('lab');
    await page.waitForLoadState('networkidle').catch(() => {});
    await page.waitForTimeout(350);
    const labFilterCheck = await page.evaluate(() => {
      const rows = Array.from(document.querySelectorAll('table.bk-table tbody tr'));
      const bookBtns = Array.from(document.querySelectorAll('table.bk-table tbody button')).filter((b) =>
        /Book|Mượn phòng/i.test((b.textContent || '').trim())
      );
      return { rowCount: rows.length, bookBtnTexts: bookBtns.map((b) => b.textContent?.trim()) };
    });
    record(
      'Rooms [Labs Filter]: Filtering kind=lab renders lab rows with ZERO Book buttons',
      labFilterCheck.rowCount > 0 && labFilterCheck.bookBtnTexts.length === 0 && roomsEnCheck.bookableLabs.length === 0,
      JSON.stringify(labFilterCheck)
    );
    // Reset filter
    await page.locator('select[aria-label="Room type"]').selectOption('');
    await page.waitForTimeout(250);

    // Switch Rooms to VI & capture ui_10_rooms_vi.png
    await setHeaderLocale(page, 'VI');
    await page.waitForTimeout(350);
    const roomsViText = await page.evaluate(() => document.body.innerText || '');
    const roomsViPartialHits = (roomsViText.match(BANNED_PARTIAL_RE) || []).length;
    const roomsViBrandHits = (roomsViText.match(BANNED_BRAND_RE) || []).length;
    record(
      'Rooms [VI]: Binary VI labels, Term 20261, zero partial state, zero legacy brand',
      /Còn trống|Đang có lớp/.test(roomsViText) &&
        roomsViText.includes('20261') &&
        !roomsViText.includes('20252') &&
        roomsViPartialHits === 0 &&
        roomsViBrandHits === 0,
      `has20261=${roomsViText.includes('20261')}, partialHits=${roomsViPartialHits}, legacyBrandHits=${roomsViBrandHits}`
    );
    await captureShot(page, 'ui_10_rooms_vi.png');
    await setHeaderLocale(page, 'EN');

    // =========================================================================
    // 3. 3D CAMPUS MAP (EN) — Canvas, 4 Exact Gates, Click C7, Screenshot
    // =========================================================================
    await clickNavTab(page, /^Campus Map$/i);
    await page.waitForTimeout(1000);

    const mapCanvasCheck = await page.evaluate(() => {
      const c = document.querySelector('canvas.maplibregl-canvas');
      if (!c) return null;
      const r = c.getBoundingClientRect();
      return { width: Math.round(r.width), height: Math.round(r.height), clientW: c.width, clientH: c.height };
    });
    record(
      '3D Map [Canvas]: MapLibre WebGL canvas renders (width > 400, height > 300)',
      Boolean(mapCanvasCheck && mapCanvasCheck.width > 400 && mapCanvasCheck.height > 300),
      JSON.stringify(mapCanvasCheck)
    );

    const gateCheck = await page.evaluate(async () => {
      const res = await fetch('/api/v1/map/campus.geojson');
      const gj = await res.json();
      const gates = (gj.features || [])
        .filter((f) => (f.properties?.feature_type || f.properties?.feature_kind) === 'gate')
        .map((f) => ({
          code: f.properties?.code,
          name_vi: f.properties?.name_vi,
          name_en: f.properties?.name_en,
        }));
      const badGate = gates.filter((g) => /Tạ Quang Bửu|Ta Quang Buu/i.test(`${g.name_vi || ''} ${g.name_en || ''}`));
      return { count: gates.length, gates, badGateCount: badGate.length };
    });
    record(
      '3D Map [Gates]: Exact 4 HUST gates (2 Dai Co Viet + Parabol + Tran Dai Nghia, ZERO TQB gate)',
      gateCheck.count === 4 && gateCheck.badGateCount === 0,
      JSON.stringify(gateCheck)
    );

    // Click C7 in building list and verify right-hand binary room panel
    const c7Btn = page.locator('aside button').filter({ hasText: /\bC7\b/ }).first();
    await c7Btn.waitFor({ state: 'visible', timeout: 8000 });
    await c7Btn.click();
    await page.waitForLoadState('networkidle').catch(() => {});
    await page.waitForTimeout(1400);

    const mapPanelText = await page.locator('aside').innerText();
    record(
      '3D Map [C7 Panel]: Clicking C7 renders right-hand binary room availability panel',
      mapPanelText.includes('C7') && /Available|In use|Maintenance/i.test(mapPanelText) && !/free_partial|Partially free/i.test(mapPanelText),
      `preview=${JSON.stringify(mapPanelText.slice(0, 140))}`
    );
    await auditEnglishPurity(page, '03_map_3d_en', knownProperNames);
    await captureShot(page, 'ui_03_map_3d_en.png');

    // =========================================================================
    // 4a. STUDENT WORKFLOWS (Bookings, Labs, Incidents, Quick Incident Modal, Logout)
    // =========================================================================
    await clickNavTab(page, /^Room Booking$/i);
    const stuBookingTabs = await page.evaluate(() =>
      Array.from(document.querySelectorAll('[role="tablist"] [role="tab"]')).map((el) => (el.textContent || '').trim())
    );
    const stuTabsOk =
      stuBookingTabs.some((t) => /Ta Quang Buu Library/i.test(t)) &&
      stuBookingTabs.some((t) => /My requests/i.test(t)) &&
      !stuBookingTabs.some((t) => /Club|Make-up|Approval/i.test(t));
    record(
      'Student [Bookings]: Shows ONLY Ta Quang Buu Library + My requests (NO Club Event, NO Make-up)',
      stuTabsOk,
      JSON.stringify(stuBookingTabs)
    );
    await auditEnglishPurity(page, '04a_bookings_student_en', knownProperNames);

    await clickNavTab(page, /^Laboratories$/i);
    await page.waitForTimeout(400);
    const stuLabsText = await page.evaluate(() => document.body.innerText || '');
    const stuSafetyHits = stuLabsText.match(BANNED_SAFETY_RE) || [];
    const stuSafetyCheckboxes = await page.locator('input[type="checkbox"]').count();
    record(
      'Student [Labs]: ZERO safety-briefing badges or checkboxes',
      stuSafetyHits.length === 0 && stuSafetyCheckboxes === 0,
      `safetyHits=${JSON.stringify(stuSafetyHits)}, checkboxes=${stuSafetyCheckboxes}`
    );
    await auditEnglishPurity(page, '04a_labs_student_en', knownProperNames);

    await clickNavTab(page, /^Maintenance$/i);
    await page.waitForTimeout(350);
    await auditEnglishPurity(page, '04a_incidents_student_en', knownProperNames);

    // Open Quick Incident Modal and verify 4 clean fields + ZERO routing-explainer text
    await page.locator('#main-header button').filter({ hasText: /Report issue/i }).first().click();
    const incDialog = page.locator('dialog[open]');
    await incDialog.waitFor({ state: 'visible', timeout: 6000 });
    await page.waitForTimeout(250);
    const incModalCheck = await page.evaluate(() => {
      const dlg = document.querySelector('dialog[open]');
      if (!dlg) return null;
      const inputs = dlg.querySelectorAll('input[type="text"]');
      const selects = dlg.querySelectorAll('select');
      const textareas = dlg.querySelectorAll('textarea');
      const text = dlg.innerText || '';
      const routingExplainerHits = text.match(/4-tier|auto-route|routing|Ban QLTN|Ban CSVC|SLA|tự động chuyển/gi) || [];
      return {
        textInputCount: inputs.length,
        roomValue: inputs[0]?.value ?? null,
        selectCount: selects.length,
        textareaCount: textareas.length,
        descValue: textareas[0]?.value ?? null,
        routingExplainerHits,
        textPreview: text.slice(0, 220),
      };
    });
    record(
      'Student [Quick Incident Modal]: 4 clean fields (empty Room & Description) & ZERO routing-explainer text',
      Boolean(
        incModalCheck &&
          incModalCheck.textInputCount === 1 &&
          incModalCheck.roomValue === '' &&
          incModalCheck.selectCount === 2 &&
          incModalCheck.textareaCount === 1 &&
          incModalCheck.descValue === '' &&
          incModalCheck.routingExplainerHits.length === 0
      ),
      JSON.stringify(incModalCheck)
    );
    await auditEnglishPurity(page, '06_incident_modal_en', knownProperNames);
    await captureShot(page, 'ui_06_incident_modal_en.png');
    await incDialog.getByRole('button', { name: /Cancel|Close/i }).first().click();
    await incDialog.waitFor({ state: 'hidden', timeout: 5000 }).catch(() => {});

    // Real Logout test -> returns to logged-out Landing Page
    const stuLogoutStatus = await logoutViaUI(page);
    record(
      'Auth [Real Logout]: Clicking logout-btn revokes session and returns to Landing Page',
      stuLogoutStatus === 204 || stuLogoutStatus === 200,
      `status=${stuLogoutStatus}`
    );

    // =========================================================================
    // 4b. CLUB OFFICER (clb01@student.oufm.demo)
    // =========================================================================
    await loginWithCredentials(page, 'clb01@student.oufm.demo');
    await setHeaderLocale(page, 'EN');
    await clickNavTab(page, /^Room Booking$/i);
    const clubBookingTabs = await page.evaluate(() =>
      Array.from(document.querySelectorAll('[role="tablist"] [role="tab"]')).map((el) => (el.textContent || '').trim())
    );
    const clubTabBtn = page.getByRole('tab', { name: /Club Events/i });
    await clubTabBtn.waitFor({ state: 'visible', timeout: 6000 });
    await clubTabBtn.click();
    await page.waitForTimeout(300);

    const clubTitleEmpty = await page.evaluate(() => {
      const inputs = Array.from(document.querySelectorAll('main input[type="text"]'));
      return inputs.map((i) => ({ placeholder: i.getAttribute('placeholder'), value: i.value }));
    });
    record(
      'Club Officer [Bookings]: Shows Library + Club Events with EMPTY title/room inputs',
      clubBookingTabs.some((t) => /Ta Quang Buu Library/i.test(t)) &&
        clubBookingTabs.some((t) => /Club Events/i.test(t)) &&
        !clubBookingTabs.some((t) => /Make-up/i.test(t)) &&
        clubTitleEmpty.length >= 2 &&
        clubTitleEmpty.every((i) => i.value === ''),
      JSON.stringify({ tabs: clubBookingTabs, inputs: clubTitleEmpty })
    );
    await auditEnglishPurity(page, '04_bookings_club_en', knownProperNames);
    await captureShot(page, 'ui_04_bookings_club_en.png');
    await logoutViaUI(page);

    // =========================================================================
    // 4c. LECTURER (giangvien@oufm.demo)
    // =========================================================================
    await loginWithCredentials(page, 'giangvien@oufm.demo');
    await setHeaderLocale(page, 'EN');
    await clickNavTab(page, /^Room Booking$/i);
    const lecBookingTabs = await page.evaluate(() =>
      Array.from(document.querySelectorAll('[role="tablist"] [role="tab"]')).map((el) => (el.textContent || '').trim())
    );
    record(
      'Lecturer [Bookings]: Shows Make-up Class + My requests ONLY (NO Library, NO Club Events)',
      lecBookingTabs.some((t) => /Make-up Class/i.test(t)) &&
        !lecBookingTabs.some((t) => /Ta Quang Buu Library|Club Events/i.test(t)),
      JSON.stringify(lecBookingTabs)
    );
    await auditEnglishPurity(page, '04c_bookings_lecturer_en', knownProperNames);

    await clickNavTab(page, /^Laboratories$/i);
    await page.waitForTimeout(450);
    const lecLabTabs = await page.evaluate(() =>
      Array.from(document.querySelectorAll('[role="tablist"] [role="tab"]')).map((el) => (el.textContent || '').trim())
    );
    const lecSafetyHits = ((await page.evaluate(() => document.body.innerText || '')).match(BANNED_SAFETY_RE) || []);
    const lecHasRosterAndExc =
      lecLabTabs.some((t) => /Members/i.test(t)) && lecLabTabs.some((t) => /Access requests/i.test(t));
    record(
      'Lecturer [Labs]: Allows roster & exception management with ZERO safety briefing',
      lecHasRosterAndExc && lecSafetyHits.length === 0,
      `tabs=${JSON.stringify(lecLabTabs)}, safetyHits=${JSON.stringify(lecSafetyHits)}`
    );
    // Click Members tab to inspect roster view too
    if (lecLabTabs.some((t) => /Members/i.test(t))) {
      await page.getByRole('tab', { name: /Members/i }).click();
      await page.waitForLoadState('networkidle').catch(() => {});
      await page.waitForTimeout(350);
    }
    await auditEnglishPurity(page, '05_labs_lecturer_en', knownProperNames);
    await captureShot(page, 'ui_05_labs_lecturer_en.png');
    await logoutViaUI(page);

    // =========================================================================
    // 4d. UNION OFFICER (doanhoi01@student.oufm.demo) — Club Rep Grant & Revoke
    // =========================================================================
    await loginWithCredentials(page, 'doanhoi01@student.oufm.demo');
    await setHeaderLocale(page, 'EN');
    await clickNavTab(page, /^Administration$/i);
    await page.waitForTimeout(400);
    const unionAdminTabs = await page.evaluate(() =>
      Array.from(document.querySelectorAll('[role="tablist"] [role="tab"]')).map((el) => (el.textContent || '').trim())
    );
    record(
      'Union Officer [Admin]: Shows ONLY Club Representatives tab (NO RBAC, NO Audit, NO Timetable Import)',
      unionAdminTabs.length === 1 && /^Club Representatives$/i.test(unionAdminTabs[0]),
      JSON.stringify(unionAdminTabs)
    );
    await auditEnglishPurity(page, '04d_admin_union_en', knownProperNames);

    // Test Grant & Revoke student club authorization cleanly
    const stuEmailInput = page.locator('main input[type="text"]').first();
    const clubSelect = page.locator('main select').first();
    await stuEmailInput.fill('sv01@student.oufm.demo');
    const firstClubVal = await clubSelect.evaluate((sel) => {
      const opt = Array.from(sel.options).find((o) => o.value);
      return opt ? opt.value : '';
    });
    await clubSelect.selectOption(firstClubVal);
    const grantRespPromise = page.waitForResponse(
      (r) => r.url().includes('/api/v1/admin/club-authorizations') && r.request().method() === 'POST',
      { timeout: 10000 }
    );
    await page.getByRole('button', { name: /Approve representative/i }).click();
    const grantResp = await grantRespPromise;
    const grantedData = await grantResp.json().catch(() => null);
    await page.waitForLoadState('networkidle').catch(() => {});
    await page.waitForTimeout(350);

    // Now revoke the newly granted authorization for sv01@student.oufm.demo
    let revokeStatus = null;
    if (grantResp.status() === 201 && grantedData?.id) {
      const svRow = page.locator('table.bk-table tbody tr').filter({ hasText: 'sv01@student.oufm.demo' }).first();
      const revokeBtn = svRow.getByRole('button', { name: /^Revoke$/i });
      const revRespPromise = page.waitForResponse(
        (r) => r.url().includes(`/api/v1/admin/club-authorizations/${grantedData.id}`) && r.request().method() === 'DELETE',
        { timeout: 10000 }
      );
      await revokeBtn.click();
      const revResp = await revRespPromise;
      revokeStatus = revResp.status();
      await page.waitForTimeout(300);
    }
    record(
      'Union Officer [Club Auth Lifecycle]: Grant & revoke student club representative succeeds cleanly',
      grantResp.status() === 201 && revokeStatus === 200,
      `grantStatus=${grantResp.status()} grantedId=${grantedData?.id ?? null} revokeStatus=${revokeStatus}`
    );
    await logoutViaUI(page);

    // =========================================================================
    // 4e. SECURITY GUARD (baove@oufm.demo)
    // =========================================================================
    await loginWithCredentials(page, 'baove@oufm.demo');
    await setHeaderLocale(page, 'EN');
    const guardNav = await getNavTabLabels(page);
    const guardNavClean =
      guardNav.length === 3 &&
      guardNav.some((l) => /Security/i.test(l)) &&
      guardNav.some((l) => /Campus Map/i.test(l)) &&
      guardNav.some((l) => /Maintenance/i.test(l)) &&
      !guardNav.some((l) => /Lab|Booking|Admin|Classrooms|More/i.test(l));
    record(
      'Security Guard [Nav]: Shows ONLY Security Schedule, Campus Map, Maintenance (NO labs/bookings/admin/rooms)',
      guardNavClean,
      JSON.stringify(guardNav)
    );
    await auditEnglishPurity(page, '04e_security_guard_en', knownProperNames);
    await logoutViaUI(page);

    // =========================================================================
    // 4f. ACADEMIC AFFAIRS (bandaotao@oufm.demo) — Real TKB20261-FULL.xlsx Upload
    // =========================================================================
    await loginWithCredentials(page, 'bandaotao@oufm.demo');
    await setHeaderLocale(page, 'EN');
    await clickNavTab(page, /^Administration$/i);
    await page.waitForTimeout(350);
    const aaAdminTabs = await page.evaluate(() =>
      Array.from(document.querySelectorAll('[role="tablist"] [role="tab"]')).map((el) => (el.textContent || '').trim())
    );
    record(
      'Academic Affairs [Admin]: Shows ONLY Timetable Sync (Excel) tab',
      aaAdminTabs.length === 1 && /^Timetable Sync \(Excel\)$/i.test(aaAdminTabs[0]),
      JSON.stringify(aaAdminTabs)
    );

    // Upload real TKB20261-FULL.xlsx via UI file input
    const fileInput = page.locator('[data-testid="timetable-xlsx-input"]');
    await fileInput.setInputFiles(XLSX_PATH);
    await page.waitForTimeout(200);
    const uploadRespPromise = page.waitForResponse(
      (r) => r.url().includes('/api/v1/admin/timetable/import') && r.request().method() === 'POST',
      { timeout: 45000 }
    );
    await page.locator('[data-testid="timetable-upload-btn"]').click();
    const uploadResp = await uploadRespPromise;
    const uploadJson = await uploadResp.json().catch(() => null);
    await page.waitForLoadState('networkidle').catch(() => {});
    await page.waitForTimeout(450);

    record(
      'Academic Affairs [Excel Upload]: Real TKB20261-FULL.xlsx imports 14,106 active rows cleanly',
      uploadResp.status() === 200 && uploadJson?.term_code === '20261' && uploadJson?.imported_rows === 14106,
      JSON.stringify(uploadJson)
    );
    await auditEnglishPurity(page, '07_admin_import_en', knownProperNames);
    await captureShot(page, 'ui_07_admin_import_en.png');
    await logoutViaUI(page);

    // =========================================================================
    // 4g. SYSTEM ADMIN (quantri@oufm.demo) — All 4 Tabs + Activity Log Verify
    // =========================================================================
    await loginWithCredentials(page, 'quantri@oufm.demo');
    await setHeaderLocale(page, 'EN');
    await clickNavTab(page, /^Administration$/i);
    await page.waitForTimeout(400);
    const sysAdminTabs = await page.evaluate(() =>
      Array.from(document.querySelectorAll('[role="tablist"] [role="tab"]')).map((el) => (el.textContent || '').trim())
    );
    record(
      'System Admin [Admin]: Shows all 4 tabs (Role Management, Club Representatives, Timetable Sync, Activity Log)',
      sysAdminTabs.length === 4,
      JSON.stringify(sysAdminTabs)
    );
    await auditEnglishPurity(page, '04g_admin_rbac_en', knownProperNames);

    // Click Activity Log tab and verify integrity check passes
    await page.getByRole('tab', { name: /^Activity Log$/i }).click();
    await page.waitForLoadState('networkidle').catch(() => {});
    await page.waitForTimeout(350);
    const verifyRespPromise = page.waitForResponse(
      (r) => r.url().includes('/api/v1/audit/verify') && r.request().method() === 'GET',
      { timeout: 10000 }
    );
    await page.getByRole('button', { name: /Verify integrity/i }).click();
    const verifyResp = await verifyRespPromise;
    const verifyJson = await verifyResp.json().catch(() => null);
    await page.waitForTimeout(300);
    record(
      'System Admin [Activity Log]: HMAC-SHA256 integrity verification returns valid=true',
      verifyResp.status() === 200 && verifyJson?.valid === true && (verifyJson?.checked_count || 0) > 0,
      JSON.stringify(verifyJson)
    );
    await auditEnglishPurity(page, '04g_admin_audit_en', knownProperNames);
    await logoutViaUI(page);
    await context.close();

    // =========================================================================
    // 4h. MOBILE VIEWPORT 390x844 (EN)
    // =========================================================================
    const mobileCtx = await browser.newContext({
      viewport: { width: 390, height: 844 },
      colorScheme: 'light',
    });
    const mPage = await mobileCtx.newPage();
    attachListeners(mPage, 'mobile-390');
    await mPage.goto(BASE_URL, { waitUntil: 'networkidle', timeout: 25000 });
    await setLandingLocale(mPage, 'EN');
    await mPage.waitForTimeout(300);
    const mobileLandingOverflow = await mPage.evaluate(() => ({
      scrollWidth: document.documentElement.scrollWidth,
      innerWidth: window.innerWidth,
    }));
    await loginWithCredentials(mPage, 'sv01@student.oufm.demo');
    await setHeaderLocale(mPage, 'EN');
    await mPage.waitForSelector('table.bk-table tbody tr', { timeout: 12000 });
    await mPage.waitForTimeout(400);
    const mobileRoomsOverflow = await mPage.evaluate(() => ({
      scrollWidth: document.documentElement.scrollWidth,
      innerWidth: window.innerWidth,
    }));
    record(
      'Mobile [390x844 EN]: Zero horizontal overflow (scrollWidth <= innerWidth + 2)',
      mobileLandingOverflow.scrollWidth <= mobileLandingOverflow.innerWidth + 2 &&
        mobileRoomsOverflow.scrollWidth <= mobileRoomsOverflow.innerWidth + 2,
      JSON.stringify({ landing: mobileLandingOverflow, rooms: mobileRoomsOverflow })
    );
    await captureShot(mPage, 'ui_08_mobile_390_en.png');
    await logoutViaUI(mPage);
    await mobileCtx.close();

    // =========================================================================
    // GLOBAL CLEANLINESS CHECKS (Console, Page, HTTP, CSP, External Requests)
    // =========================================================================
    record(
      'Runtime Hygiene: Zero console errors',
      report.consoleErrors.length === 0,
      report.consoleErrors.length === 0 ? '0 console errors' : JSON.stringify(report.consoleErrors.slice(0, 5))
    );
    record(
      'Runtime Hygiene: Zero uncaught page errors',
      report.pageErrors.length === 0,
      report.pageErrors.length === 0 ? '0 page errors' : JSON.stringify(report.pageErrors.slice(0, 5))
    );
    record(
      'Runtime Hygiene: Zero 4xx/5xx HTTP errors',
      report.httpErrors.length === 0,
      report.httpErrors.length === 0 ? '0 HTTP errors' : JSON.stringify(report.httpErrors.slice(0, 5))
    );
    record(
      'Runtime Hygiene: Zero CSP violations',
      report.cspViolations.length === 0,
      report.cspViolations.length === 0 ? '0 CSP violations' : JSON.stringify(report.cspViolations.slice(0, 5))
    );
    record(
      'Runtime Hygiene: Zero external network requests (100% self-hosted localhost)',
      report.externalRequests.length === 0,
      report.externalRequests.length === 0 ? '0 external requests' : JSON.stringify(report.externalRequests.slice(0, 5))
    );
  } finally {
    await browser.close();
  }

  report.finishedAt = new Date().toISOString();
  const passed = report.checks.filter((c) => c.pass).length;
  const failed = report.checks.filter((c) => !c.pass).length;
  report.summary = {
    total: report.checks.length,
    passed,
    failed,
    allPassed: failed === 0,
    screenshotsCaptured: report.screenshots.length,
  };

  fs.writeFileSync(REPORT_PATH, JSON.stringify(report, null, 2), 'utf-8');
  console.log(`\nSaved E2E v4 receipt -> ${REPORT_PATH}`);
  console.log(`Summary: ${passed}/${report.checks.length} passed, ${failed} failed, ${report.screenshots.length} screenshots captured`);
  if (failed > 0) {
    process.exitCode = 1;
  }
}

run().catch((err) => {
  console.error('[FATAL]', err);
  process.exit(1);
});
