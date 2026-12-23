// SPDX-License-Identifier: GPL-3.0-or-later
// Minimal browser-side model helpers for the local PWA spike.

const SCOPED_MARKER = 1n << 127n;
const DEVICE_SHIFT = 63n;
const SEQUENCE_MASK = (1n << 63n) - 1n;
const MAX_COUNTER = 0xffffffff;

const TASK_FIELDS = ["title", "notes", "done", "due", "assignee"];
const EVENT_FIELDS = [
  "title",
  "start_ms",
  "end_ms",
  "all_day",
  "zone",
  "notes",
  "location",
  "recurrence",
];

function zeroStamp() {
  return { wall_ms: 0, counter: 0, device: "0" };
}

// Device ids must survive JSON round trips even though they are full u64 values.
// JSON.parse would round values above 2^53, so quote them while parsing and
// restore raw numbers only when sending to Rust.
export function parseHouseholdJson(text) {
  const safe = text.replace(/("device"\s*:\s*)(\d+)/g, '$1"$2"');
  const household = JSON.parse(safe);
  if (!isHousehold(household)) {
    throw new Error("The hub returned an invalid household");
  }
  return household;
}

export function stringifyHousehold(household) {
  return JSON.stringify(household).replace(
    /("device"\s*:\s*)"(\d+)"/g,
    "$1$2",
  );
}

export function isHousehold(value) {
  return (
    value !== null &&
    typeof value === "object" &&
    value.events !== null &&
    typeof value.events === "object" &&
    !Array.isArray(value.events) &&
    value.tasks !== null &&
    typeof value.tasks === "object" &&
    !Array.isArray(value.tasks) &&
    Array.isArray(value.names) &&
    value.names.length === 2 &&
    value.names.every(
      (name) =>
        name !== null &&
        typeof name === "object" &&
        typeof name.value === "string" &&
        name.stamp !== null &&
        typeof name.stamp === "object",
    )
  );
}

export function emptyHousehold() {
  return {
    events: {},
    tasks: {},
    names: [
      { value: "", stamp: zeroStamp() },
      { value: "", stamp: zeroStamp() },
    ],
  };
}

export function randomDeviceId() {
  const words = new Uint32Array(2);
  crypto.getRandomValues(words);
  let value = (BigInt(words[0]) << 32n) | BigInt(words[1]);
  if (value === 0n) value = 1n;
  return value.toString();
}

// Remember only (wall_ms, counter) from the largest observed stamp, matching
// Rust's Clock::observe; the local device id is retained separately.
export function clockFromHousehold(household, device) {
  let wall_ms = 0;
  let counter = 0;
  const consider = (value) => {
    if (
      value === null ||
      typeof value !== "object" ||
      value.stamp === null ||
      typeof value.stamp !== "object"
    ) {
      return;
    }
    const stamp = value.stamp;
    if (
      stamp.wall_ms > wall_ms ||
      (stamp.wall_ms === wall_ms && stamp.counter > counter)
    ) {
      wall_ms = stamp.wall_ms;
      counter = stamp.counter;
    }
  };
  for (const record of Object.values(household.events)) {
    for (const field of Object.values(record)) consider(field);
  }
  for (const record of Object.values(household.tasks)) {
    for (const field of Object.values(record)) consider(field);
  }
  for (const name of household.names) consider(name);
  return { wall_ms, counter, device };
}

export function tick(clock, nowMs) {
  let wall_ms = Math.max(nowMs, clock.wall_ms);
  let counter;
  if (wall_ms !== clock.wall_ms) {
    counter = 0;
  } else if (clock.counter < MAX_COUNTER) {
    counter = clock.counter + 1;
  } else {
    wall_ms += 1;
    counter = 0;
  }
  clock.wall_ms = wall_ms;
  clock.counter = counter;
  return { wall_ms, counter, device: clock.device };
}

export function allocateRecordId(household, device) {
  const deviceBig = BigInt(device);
  let maxSequence = 0n;
  for (const map of [household.events, household.tasks]) {
    for (const key of Object.keys(map)) {
      const id = BigInt(key);
      if ((id & SCOPED_MARKER) === 0n) continue;
      const idDevice = (id >> DEVICE_SHIFT) & ((1n << 64n) - 1n);
      if (idDevice !== deviceBig) continue;
      const sequence = id & SEQUENCE_MASK;
      if (sequence > maxSequence) maxSequence = sequence;
    }
  }
  const sequence = maxSequence + 1n;
  if (sequence > SEQUENCE_MASK) {
    throw new Error("The record id space for this device is exhausted");
  }
  return (
    SCOPED_MARKER |
    (deviceBig << DEVICE_SHIFT) |
    sequence
  ).toString();
}

function stampCopy(stamp) {
  return { ...stamp };
}

function upsertRecord(household, bucket, fields, clock, nowMs, id, normalized) {
  const stamp = tick(clock, nowMs);
  let record = household[bucket][id];
  if (!record) {
    record = { deleted: { value: false, stamp: stampCopy(stamp) } };
    for (const field of fields) {
      record[field] = { value: normalized[field], stamp: stampCopy(stamp) };
    }
    household[bucket][id] = record;
    return;
  }
  let changed = false;
  for (const field of fields) {
    const current = record[field]?.value;
    if (JSON.stringify(current) !== JSON.stringify(normalized[field])) {
      record[field] = { value: normalized[field], stamp: stampCopy(stamp) };
      changed = true;
    }
  }
  if (changed || record.deleted.value) {
    record.deleted = { value: false, stamp: stampCopy(stamp) };
  }
}

export function upsertTask(household, clock, nowMs, id, draft) {
  if (typeof id !== "string" || id.length === 0) {
    throw new Error("A task record id is required");
  }
  const title = typeof draft.title === "string" ? draft.title : "";
  if (title.trim().length === 0) {
    throw new Error("Task title must not be empty");
  }
  const normalized = {
    title,
    notes: typeof draft.notes === "string" ? draft.notes : "",
    done: Boolean(draft.done),
    due: draft.due ? String(draft.due) : null,
    assignee: draft.assignee === "A" || draft.assignee === "B" ? draft.assignee : null,
  };
  upsertRecord(
    household,
    "tasks",
    TASK_FIELDS,
    clock,
    nowMs,
    id,
    normalized,
  );
}

export function upsertEvent(household, clock, nowMs, id, draft) {
  if (typeof id !== "string" || id.length === 0) {
    throw new Error("An event record id is required");
  }
  const title = typeof draft.title === "string" ? draft.title : "";
  if (title.trim().length === 0) {
    throw new Error("Event title must not be empty");
  }
  const start_ms = draft.start_ms;
  const end_ms = draft.end_ms;
  if (!Number.isSafeInteger(start_ms) || !Number.isSafeInteger(end_ms)) {
    throw new Error("Event start and end must be valid dates");
  }
  if (end_ms < start_ms) {
    throw new Error("An event must not end before it starts");
  }
  const normalized = {
    title,
    start_ms,
    end_ms,
    all_day: Boolean(draft.all_day),
    zone: typeof draft.zone === "string" && draft.zone ? draft.zone : "UTC",
    notes: typeof draft.notes === "string" ? draft.notes : "",
    location: typeof draft.location === "string" ? draft.location : "",
    recurrence: draft.recurrence ?? null,
  };
  upsertRecord(
    household,
    "events",
    EVENT_FIELDS,
    clock,
    nowMs,
    id,
    normalized,
  );
}
