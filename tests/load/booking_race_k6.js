import http from 'k6/http';
import { check } from 'k6';
import { Counter, Trend } from 'k6/metrics';

const BASE_URL = __ENV.OUFM_URL || 'http://127.0.0.1:8080';
const DEMO_EMAIL = __ENV.OUFM_EMAIL || 'sv01@student.oufm.demo';
const DEMO_PASSWORD = __ENV.OUFM_PASSWORD || 'BKSpace@2026';
const OUTPUT_JSON = __ENV.K6_OUT_JSON || 'k6_race_and_load.json';

// Test A metrics
const availDuration = new Trend('avail_duration_ms', true);
const recommendDuration = new Trend('recommend_duration_ms', true);
const readReqCount = new Counter('read_req_total');
const readErrCount = new Counter('read_req_errors');

// Test B metrics
const raceDuration = new Trend('race_duration_ms', true);
const race201 = new Counter('race_201_created');
const race409 = new Counter('race_409_conflict');
const raceOther = new Counter('race_other_status');
const raceGist23P01 = new Counter('race_gist_23p01');

export const options = {
  scenarios: {
    read_load: {
      executor: 'constant-vus',
      vus: 20,
      duration: '10s',
      exec: 'readLoad',
      tags: { test_phase: 'read_load' },
    },
    booking_race: {
      executor: 'per-vu-iterations',
      vus: 50,
      iterations: 1,
      startTime: '11s',
      maxDuration: '30s',
      exec: 'bookingRace',
      tags: { test_phase: 'booking_race' },
    },
  },
  thresholds: {
    read_req_errors: ['count==0'],
    race_201_created: ['count==1'],
    race_409_conflict: ['count==49'],
    race_other_status: ['count==0'],
  },
};

export function setup() {
  const loginRes = http.post(
    `${BASE_URL}/api/v1/auth/login`,
    JSON.stringify({ email: DEMO_EMAIL, password: DEMO_PASSWORD }),
    {
      headers: {
        'Content-Type': 'application/json',
        Accept: 'application/json',
        Origin: BASE_URL,
      },
    }
  );
  if (loginRes.status !== 200) {
    throw new Error(`k6 setup login failed: HTTP ${loginRes.status} ${loginRes.body}`);
  }
  const body = loginRes.json();
  const sidArr = loginRes.cookies && loginRes.cookies.bkspace_sid;
  const sidVal = sidArr && sidArr.length > 0 ? sidArr[0].value : '';
  if (!sidVal || !body.csrf_token) {
    throw new Error('k6 setup missing bkspace_sid cookie or csrf_token');
  }

  // Ensure no leftover race booking on 2026-12-28 TQB-505 before Test B
  const listRes = http.get(
    `${BASE_URL}/api/v1/bookings?purpose=tqb_group_study&room_code=TQB-505`,
    {
      headers: {
        Cookie: `bkspace_sid=${sidVal}`,
        Accept: 'application/json',
      },
    }
  );
  if (listRes.status === 200) {
    const bookings = (listRes.json() || {}).bookings || [];
    for (const b of bookings) {
      if (
        b.title === 'k6 Concurrency Race TQB-505' &&
        (b.status === 'approved' || b.status === 'pending_approval')
      ) {
        http.post(
          `${BASE_URL}/api/v1/bookings/${b.id}/cancel`,
          JSON.stringify({ reason: 'k6 pre-run cleanup' }),
          {
            headers: {
              Cookie: `bkspace_sid=${sidVal}`,
              'X-CSRF-Token': body.csrf_token,
              'Content-Type': 'application/json',
              Origin: BASE_URL,
            },
          }
        );
      }
    }
  }

  return {
    cookie: `bkspace_sid=${sidVal}`,
    csrf: body.csrf_token,
  };
}

export function readLoad(data) {
  const getRes = http.get(
    `${BASE_URL}/api/v1/rooms/availability?date=2026-09-21&start_min=505&end_min=605`,
    {
      headers: {
        Cookie: data.cookie,
        Accept: 'application/json',
      },
      tags: { endpoint: 'rooms_availability' },
    }
  );
  readReqCount.add(1);
  availDuration.add(getRes.timings.duration);
  if (getRes.status !== 200) {
    readErrCount.add(1);
  }
  check(getRes, {
    'availability 200': (r) => r.status === 200,
  });

  const recRes = http.post(
    `${BASE_URL}/api/v1/recommendations/rooms`,
    JSON.stringify({
      anchor_building_code: 'C7',
      purpose: 'makeup_class',
      date: '2026-09-21',
      start_min: 505,
      end_min: 605,
      attendees: 55,
      required_equipment: ['projector'],
      preferred_equipment: ['ac'],
      preset: 'makeup_class',
      limit: 10,
    }),
    {
      headers: {
        Cookie: data.cookie,
        'X-CSRF-Token': data.csrf,
        'Content-Type': 'application/json',
        Accept: 'application/json',
        Origin: BASE_URL,
      },
      tags: { endpoint: 'recommendations_rooms' },
    }
  );
  readReqCount.add(1);
  recommendDuration.add(recRes.timings.duration);
  if (recRes.status !== 200) {
    readErrCount.add(1);
  }
  check(recRes, {
    'recommend 200': (r) => r.status === 200,
  });
}

export function bookingRace(data) {
  const payload = JSON.stringify({
    room_code: 'TQB-505',
    purpose: 'tqb_group_study',
    title: 'k6 Concurrency Race TQB-505',
    start_at: '2026-12-28T02:00:00Z',
    end_at: '2026-12-28T04:00:00Z',
    attendee_count: 3,
    member_mssvs: ['20990001', '20990002', '20990003'],
  });

  const res = http.post(`${BASE_URL}/api/v1/bookings`, payload, {
    headers: {
      Cookie: data.cookie,
      'X-CSRF-Token': data.csrf,
      'Content-Type': 'application/json',
      Accept: 'application/json',
      Origin: BASE_URL,
    },
    tags: { endpoint: 'bookings_race_tqb505' },
  });

  raceDuration.add(res.timings.duration);
  if (res.status === 201) {
    race201.add(1);
  } else if (res.status === 409) {
    race409.add(1);
    try {
      const j = res.json();
      if (j && j.error && j.error.pg_sqlstate === '23P01') {
        raceGist23P01.add(1);
      }
    } catch (_) {
      // ignore parse error
    }
  } else {
    raceOther.add(1);
  }
}

export function teardown(data) {
  // Clean up the single winning TQB-505 race booking so DB remains clean
  const listRes = http.get(
    `${BASE_URL}/api/v1/bookings?purpose=tqb_group_study&room_code=TQB-505`,
    {
      headers: {
        Cookie: data.cookie,
        Accept: 'application/json',
      },
    }
  );
  if (listRes.status === 200) {
    const bookings = (listRes.json() || {}).bookings || [];
    for (const b of bookings) {
      if (
        b.title === 'k6 Concurrency Race TQB-505' &&
        (b.status === 'approved' || b.status === 'pending_approval')
      ) {
        http.post(
          `${BASE_URL}/api/v1/bookings/${b.id}/cancel`,
          JSON.stringify({ reason: 'k6 post-run cleanup' }),
          {
            headers: {
              Cookie: data.cookie,
              'X-CSRF-Token': data.csrf,
              'Content-Type': 'application/json',
              Origin: BASE_URL,
            },
          }
        );
      }
    }
  }

  // Logout k6 setup session
  http.post(`${BASE_URL}/api/v1/auth/logout`, JSON.stringify({}), {
    headers: {
      Cookie: data.cookie,
      'X-CSRF-Token': data.csrf,
      'Content-Type': 'application/json',
      Origin: BASE_URL,
    },
  });
}

function metricVals(data, name) {
  const m = data.metrics && data.metrics[name];
  return (m && m.values) || {};
}

export function handleSummary(data) {
  const avail = metricVals(data, 'avail_duration_ms');
  const rec = metricVals(data, 'recommend_duration_ms');
  const readTotal = metricVals(data, 'read_req_total').count || 0;
  const readErr = metricVals(data, 'read_req_errors').count || 0;
  const httpDur = metricVals(data, 'http_req_duration');

  const created = metricVals(data, 'race_201_created').count || 0;
  const conflict = metricVals(data, 'race_409_conflict').count || 0;
  const other = metricVals(data, 'race_other_status').count || 0;
  const gist23p01 = metricVals(data, 'race_gist_23p01').count || 0;
  const raceDur = metricVals(data, 'race_duration_ms');

  const receipt = {
    suite: 'oufm_k6_load_and_concurrency_race_v4',
    target: BASE_URL,
    executed_at_utc: new Date().toISOString(),
    test_a_read_load: {
      vus: 20,
      duration_secs: 10,
      total_requests: readTotal,
      errors: readErr,
      throughput_req_per_sec: Number((readTotal / 10.0).toFixed(2)),
      rooms_availability_ms: {
        min: Number((avail.min || 0).toFixed(3)),
        p50: Number((avail.med || 0).toFixed(3)),
        avg: Number((avail.avg || 0).toFixed(3)),
        p95: Number((avail['p(95)'] || 0).toFixed(3)),
        p99: Number((avail['p(99)'] || 0).toFixed(3)),
        max: Number((avail.max || 0).toFixed(3)),
      },
      recommendations_rooms_ms: {
        min: Number((rec.min || 0).toFixed(3)),
        p50: Number((rec.med || 0).toFixed(3)),
        avg: Number((rec.avg || 0).toFixed(3)),
        p95: Number((rec['p(95)'] || 0).toFixed(3)),
        p99: Number((rec['p(99)'] || 0).toFixed(3)),
        max: Number((rec.max || 0).toFixed(3)),
      },
      overall_http_req_duration_ms: {
        p50: Number((httpDur.med || 0).toFixed(3)),
        avg: Number((httpDur.avg || 0).toFixed(3)),
        p95: Number((httpDur['p(95)'] || 0).toFixed(3)),
        p99: Number((httpDur['p(99)'] || 0).toFixed(3)),
        max: Number((httpDur.max || 0).toFixed(3)),
      },
    },
    test_b_concurrency_race: {
      vus: 50,
      target_room: 'TQB-505',
      target_slot_utc: '2026-12-28T02:00:00Z..2026-12-28T04:00:00Z',
      created_201: created,
      conflict_409: conflict,
      gist_23p01_sqlstate_count: gist23p01,
      other_status: other,
      exactly_one_winner_verified: created === 1 && conflict === 49 && other === 0,
      latency_ms: {
        min: Number((raceDur.min || 0).toFixed(3)),
        p50: Number((raceDur.med || 0).toFixed(3)),
        avg: Number((raceDur.avg || 0).toFixed(3)),
        p95: Number((raceDur['p(95)'] || 0).toFixed(3)),
        p99: Number((raceDur['p(99)'] || 0).toFixed(3)),
        max: Number((raceDur.max || 0).toFixed(3)),
      },
    },
    all_passed: readErr === 0 && created === 1 && conflict === 49 && other === 0,
  };

  return {
    [OUTPUT_JSON]: JSON.stringify(receipt, null, 2),
    stdout:
      `\n=== OUFM k6 Load & Race Summary ===\n` +
      `Test A (20 VUs x 10s): ${receipt.test_a_read_load.total_requests} reqs (${receipt.test_a_read_load.throughput_req_per_sec} req/s), errors=${readErr}\n` +
      `  availability p50=${receipt.test_a_read_load.rooms_availability_ms.p50}ms p95=${receipt.test_a_read_load.rooms_availability_ms.p95}ms p99=${receipt.test_a_read_load.rooms_availability_ms.p99}ms\n` +
      `  recommend    p50=${receipt.test_a_read_load.recommendations_rooms_ms.p50}ms p95=${receipt.test_a_read_load.recommendations_rooms_ms.p95}ms p99=${receipt.test_a_read_load.recommendations_rooms_ms.p99}ms\n` +
      `Test B (50 VUs TQB-505 Race): 201=${created}, 409=${conflict} (23P01=${gist23p01}), other=${other} -> passed=${receipt.test_b_concurrency_race.exactly_one_winner_verified}\n` +
      `Saved receipt -> ${OUTPUT_JSON}\n`,
  };
}
