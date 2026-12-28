// SPDX-License-Identifier: GPL-3.0-or-later
// Browser client for the local-first Nest PWA.

import {
  allocateRecordId,
  clockFromHousehold,
  emptyHousehold,
  isHousehold,
  parseHouseholdJson,
  randomDeviceId,
  stringifyHousehold,
  upsertEvent,
  upsertTask,
} from "./model.js";

// Keep the spike database name so existing browser replicas can migrate in place.
const DB_NAME = "nest-pwa-spike";
const STORE_NAME = "state";
const STATE_KEY = "client";
const DB_VERSION = 2;
const STATE_VERSION = 2;

let dbPromise = null;
let state = null;
let syncing = false;

const els = {
  connection: document.querySelector("#connection"),
  status: document.querySelector("#status"),
  settingsForm: document.querySelector("#settings-form"),
  keyInput: document.querySelector("#pairing-key"),
  syncButton: document.querySelector("#sync-button"),
  taskList: document.querySelector("#task-list"),
  taskForm: document.querySelector("#task-form"),
  taskId: document.querySelector("#task-id"),
  taskTitle: document.querySelector("#task-title"),
  taskNotes: document.querySelector("#task-notes"),
  taskDone: document.querySelector("#task-done"),
  taskDue: document.querySelector("#task-due"),
  taskAssignee: document.querySelector("#task-assignee"),
  taskSubmit: document.querySelector("#task-submit"),
  taskCancel: document.querySelector("#task-cancel"),
  eventList: document.querySelector("#event-list"),
  eventForm: document.querySelector("#event-form"),
  eventId: document.querySelector("#event-id"),
  eventTitle: document.querySelector("#event-title"),
  eventStart: document.querySelector("#event-start"),
  eventEnd: document.querySelector("#event-end"),
  eventAllDay: document.querySelector("#event-all-day"),
  eventLocation: document.querySelector("#event-location"),
  eventNotes: document.querySelector("#event-notes"),
  eventSubmit: document.querySelector("#event-submit"),
  eventCancel: document.querySelector("#event-cancel"),
};

function openDb() {
  if (!dbPromise) {
    dbPromise = new Promise((resolve, reject) => {
      const request = indexedDB.open(DB_NAME, DB_VERSION);
      request.onupgradeneeded = () => {
        if (!request.result.objectStoreNames.contains(STORE_NAME)) {
          request.result.createObjectStore(STORE_NAME);
        }
      };
      request.onblocked = () =>
        reject(
          new Error(
            "Local data upgrade is blocked by another Nest tab. Close other Nest tabs and reload.",
          ),
        );
      request.onerror = () =>
        reject(request.error ?? new Error("cannot open IndexedDB"));
      request.onsuccess = () => {
        const db = request.result;
        db.onversionchange = () => db.close();
        resolve(db);
      };
    });
  }
  return dbPromise;
}

async function readState() {
  const db = await openDb();
  return new Promise((resolve, reject) => {
    const tx = db.transaction(STORE_NAME, "readonly");
    const request = tx.objectStore(STORE_NAME).get(STATE_KEY);
    request.onsuccess = () => resolve(request.result ?? null);
    request.onerror = () =>
      reject(request.error ?? new Error("cannot read local state"));
  });
}

async function writeState(nextState) {
  const db = await openDb();
  await new Promise((resolve, reject) => {
    const tx = db.transaction(STORE_NAME, "readwrite");
    tx.oncomplete = () => resolve();
    tx.onerror = () =>
      reject(tx.error ?? new Error("cannot save local state"));
    tx.onabort = () =>
      reject(tx.error ?? new Error("local save was aborted"));
    tx.objectStore(STORE_NAME).put(nextState, STATE_KEY);
  });
}

function normalizeState(loaded) {
  if (loaded === null || loaded === undefined) {
    return {
      household: emptyHousehold(),
      pairingKey: "",
      device: randomDeviceId(),
      lastSync: null,
      schemaVersion: STATE_VERSION,
    };
  }
  if (typeof loaded !== "object" || Array.isArray(loaded)) {
    throw new Error("Local Nest data is corrupt; it was not replaced.");
  }
  if (
    loaded.schemaVersion !== undefined &&
    (!Number.isInteger(loaded.schemaVersion) ||
      loaded.schemaVersion > STATE_VERSION)
  ) {
    throw new Error("This Nest browser data was created by a newer PWA.");
  }
  if (!loaded.household || !isHousehold(loaded.household)) {
    throw new Error("Local Nest household data is corrupt; it was not replaced.");
  }
  const household =
    loaded.household;
  const device =
    typeof loaded.device === "string" && /^\d+$/.test(loaded.device)
      ? loaded.device
      : randomDeviceId();
  return {
    ...loaded,
    household,
    device,
    pairingKey:
      typeof loaded.pairingKey === "string" ? loaded.pairingKey : "",
    lastSync: typeof loaded.lastSync === "number" ? loaded.lastSync : null,
    schemaVersion: STATE_VERSION,
  };
}

function setStatus(message, kind = "neutral") {
  els.status.textContent = message;
  els.status.dataset.kind = kind;
}

function updateConnection() {
  const online = navigator.onLine;
  els.connection.textContent = online ? "Online" : "Offline";
  els.connection.dataset.state = online ? "online" : "offline";
}

function setBusy(busy) {
  for (const element of document.querySelectorAll(
    "form button, form input, form select, form textarea",
  )) {
    element.disabled = busy;
  }
  els.syncButton.disabled = busy;
}

function browserZone() {
  try {
    return Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC";
  } catch {
    return "UTC";
  }
}

function pad(number) {
  return String(number).padStart(2, "0");
}

function toLocalInput(ms) {
  const date = new Date(ms);
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(
    date.getDate(),
  )}T${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

function fromLocalInput(value) {
  const ms = new Date(value).getTime();
  if (!Number.isFinite(ms)) {
    throw new Error("Choose a valid date and time");
  }
  return ms;
}

function formatWhen(ms, allDay) {
  if (allDay) return "All day";
  return new Intl.DateTimeFormat(undefined, {
    dateStyle: "medium",
    timeStyle: "short",
  }).format(new Date(ms));
}

function compareIds(left, right) {
  const a = BigInt(left);
  const b = BigInt(right);
  if (a < b) return -1;
  if (a > b) return 1;
  return 0;
}

function liveRecords(map) {
  return Object.entries(map).filter(
    ([, record]) => record && record.deleted && record.deleted.value !== true,
  );
}

function editButton(label, onClick) {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "secondary";
  button.textContent = label;
  button.addEventListener("click", onClick);
  return button;
}

function render() {
  els.taskList.replaceChildren();
  const tasks = liveRecords(state.household.tasks).sort(([a], [b]) =>
    compareIds(a, b),
  );
  if (tasks.length === 0) {
    const empty = document.createElement("li");
    empty.className = "empty";
    empty.textContent = "No tasks yet.";
    els.taskList.append(empty);
  }
  for (const [id, record] of tasks) {
    const item = document.createElement("li");
    item.className = "item";
    const content = document.createElement("div");
    const title = document.createElement("strong");
    title.textContent = record.title.value;
    const meta = document.createElement("span");
    meta.className = "meta";
    const parts = [record.done.value ? "Done" : "Open"];
    if (record.due?.value) parts.push(`Due ${record.due.value}`);
    if (record.assignee?.value) parts.push(`Person ${record.assignee.value}`);
    meta.textContent = parts.join(" · ");
    content.append(title, meta);
    item.append(content, editButton("Edit", () => startEditTask(id)));
    els.taskList.append(item);
  }

  els.eventList.replaceChildren();
  const events = liveRecords(state.household.events).sort(
    ([idA, a], [idB, b]) =>
      a.start_ms.value - b.start_ms.value || compareIds(idA, idB),
  );
  if (events.length === 0) {
    const empty = document.createElement("li");
    empty.className = "empty";
    empty.textContent = "No events yet.";
    els.eventList.append(empty);
  }
  for (const [id, record] of events) {
    const item = document.createElement("li");
    item.className = "item";
    const content = document.createElement("div");
    const title = document.createElement("strong");
    title.textContent = record.title.value;
    const meta = document.createElement("span");
    meta.className = "meta";
    const details = [
      formatWhen(record.start_ms.value, record.all_day.value),
    ];
    if (record.location?.value) details.push(record.location.value);
    meta.textContent = details.join(" · ");
    content.append(title, meta);
    if (record.notes?.value) {
      const notes = document.createElement("span");
      notes.className = "notes";
      notes.textContent = record.notes.value;
      content.append(notes);
    }
    item.append(content, editButton("Edit", () => startEditEvent(id)));
    els.eventList.append(item);
  }
}

function resetTaskForm() {
  els.taskForm.reset();
  els.taskId.value = "";
  els.taskSubmit.textContent = "Add task";
  els.taskCancel.hidden = true;
}

function resetEventForm() {
  els.eventForm.reset();
  els.eventId.value = "";
  els.eventSubmit.textContent = "Add event";
  els.eventCancel.hidden = true;
}

function startEditTask(id) {
  const record = state.household.tasks[id];
  if (!record || record.deleted.value) return;
  els.taskId.value = id;
  els.taskTitle.value = record.title.value;
  els.taskNotes.value = record.notes.value;
  els.taskDone.checked = Boolean(record.done.value);
  els.taskDue.value = record.due.value ?? "";
  els.taskAssignee.value = record.assignee.value ?? "";
  els.taskSubmit.textContent = "Save task";
  els.taskCancel.hidden = false;
  els.taskTitle.focus();
}

function startEditEvent(id) {
  const record = state.household.events[id];
  if (!record || record.deleted.value) return;
  els.eventId.value = id;
  els.eventTitle.value = record.title.value;
  els.eventStart.value = toLocalInput(record.start_ms.value);
  els.eventEnd.value = toLocalInput(record.end_ms.value);
  els.eventAllDay.checked = Boolean(record.all_day.value);
  els.eventLocation.value = record.location.value;
  els.eventNotes.value = record.notes.value;
  els.eventSubmit.textContent = "Save event";
  els.eventCancel.hidden = false;
  els.eventTitle.focus();
}

async function mutateAndSave(mutator) {
  const before = structuredClone(state.household);
  try {
    mutator(state.household);
    await writeState(state);
    render();
  } catch (error) {
    state.household = before;
    throw error;
  }
}

async function handleTaskSubmit(event) {
  event.preventDefault();
  if (syncing) return;
  try {
    const id =
      els.taskId.value || allocateRecordId(state.household, state.device);
    const draft = {
      title: els.taskTitle.value,
      notes: els.taskNotes.value,
      done: els.taskDone.checked,
      due: els.taskDue.value || null,
      assignee: els.taskAssignee.value || null,
    };
    await mutateAndSave((household) => {
      const clock = clockFromHousehold(household, state.device);
      upsertTask(household, clock, Date.now(), id, draft);
    });
    resetTaskForm();
    setStatus("Task saved locally. Sync to share it.", "neutral");
  } catch (error) {
    setStatus(error.message, "error");
  }
}

async function handleEventSubmit(event) {
  event.preventDefault();
  if (syncing) return;
  try {
    const id =
      els.eventId.value || allocateRecordId(state.household, state.device);
    const existing = state.household.events[id];
    const draft = {
      title: els.eventTitle.value,
      start_ms: fromLocalInput(els.eventStart.value),
      end_ms: fromLocalInput(els.eventEnd.value),
      all_day: els.eventAllDay.checked,
      zone: existing?.zone?.value ?? browserZone(),
      notes: els.eventNotes.value,
      location: els.eventLocation.value,
      recurrence: existing?.recurrence?.value ?? null,
    };
    await mutateAndSave((household) => {
      const clock = clockFromHousehold(household, state.device);
      upsertEvent(household, clock, Date.now(), id, draft);
    });
    resetEventForm();
    setStatus("Event saved locally. Sync to share it.", "neutral");
  } catch (error) {
    setStatus(error.message, "error");
  }
}

async function handleSettingsSubmit(event) {
  event.preventDefault();
  const key = els.keyInput.value.trim();
  if (key && !/^[0-9a-fA-F]{64}$/.test(key)) {
    setStatus("Pairing key must be 64 hex characters.", "error");
    return;
  }
  const previousKey = state.pairingKey;
  state.pairingKey = key;
  try {
    await writeState(state);
    setStatus(
      key ? "Pairing key saved on this device." : "Pairing key cleared.",
      "neutral",
    );
  } catch (error) {
    state.pairingKey = previousKey;
    els.keyInput.value = previousKey;
    setStatus(`Could not save pairing key: ${error.message}`, "error");
  }
}

async function syncNow() {
  if (syncing) return;
  if (!state.pairingKey) {
    setStatus("Enter the 64-character pairing key first.", "error");
    return;
  }
  syncing = true;
  setBusy(true);
  const before = structuredClone(state);
  try {
    setStatus("Saving local state before sync…");
    await writeState(state);
    setStatus("Syncing with the hub…");
    const response = await fetch("/api/sync", {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        Authorization: `Bearer ${state.pairingKey}`,
      },
      cache: "no-store",
      body: stringifyHousehold(state.household),
    });
    if (!response.ok) {
      let detail = `${response.status}`;
      try {
        const body = await response.json();
        if (body && typeof body.error === "string") detail = body.error;
      } catch {
        // Keep the HTTP status when the error body is not JSON.
      }
      throw new Error(`Hub rejected sync: ${detail}`);
    }
    const merged = parseHouseholdJson(await response.text());
    state.household = merged;
    state.lastSync = Date.now();
    try {
      await writeState(state);
    } catch (error) {
      throw error;
    }
    render();
    setStatus(`Synced at ${new Date(state.lastSync).toLocaleTimeString()}.`, "ok");
  } catch (error) {
    state = before;
    setStatus(
      `Sync failed; local data is unchanged. ${error.message}`,
      "error",
    );
  } finally {
    syncing = false;
    setBusy(false);
  }
}

async function registerServiceWorker() {
  if (!("serviceWorker" in navigator)) return;
  try {
    await navigator.serviceWorker.register("./sw.js");
  } catch (error) {
    console.warn("Service worker registration failed", error);
  }
}

function bindEvents() {
  els.settingsForm.addEventListener("submit", handleSettingsSubmit);
  els.syncButton.addEventListener("click", syncNow);
  els.taskForm.addEventListener("submit", handleTaskSubmit);
  els.taskCancel.addEventListener("click", resetTaskForm);
  els.eventForm.addEventListener("submit", handleEventSubmit);
  els.eventCancel.addEventListener("click", resetEventForm);
  window.addEventListener("online", () => {
    updateConnection();
    setStatus("Back online. Press Sync now to share local edits.");
  });
  window.addEventListener("offline", () => {
    updateConnection();
    setStatus("Offline. Edits stay on this device and can sync later.");
  });
}

async function init() {
  const loaded = await readState();
  state = normalizeState(loaded);
  await writeState(state);
  els.keyInput.value = state.pairingKey;
  render();
  updateConnection();
  if (state.lastSync) {
    setStatus(
      `Last synced ${new Date(state.lastSync).toLocaleString()}.`,
      "neutral",
    );
  } else {
    setStatus(
      "Ready. Enter a pairing key, then sync to share this device's data.",
      "neutral",
    );
  }
  void registerServiceWorker();
}

bindEvents();
init().catch((error) => {
  setStatus(`Could not open local storage: ${error.message}`, "error");
});
