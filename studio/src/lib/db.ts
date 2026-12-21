// src/lib/db.ts
// Local persistence: SQLite through tauri-plugin-sql in the desktop shell,
// localStorage in the browser preview. Stores preferences, cached
// verification results, and session history.
import Database from "@tauri-apps/plugin-sql";
import { isTauri } from "./tauri";

const DB_URL = "sqlite:lingua-studio.db";
const PREFIX = "lo-studio:";
const HISTORY_KEY = PREFIX + "history";
const MAX_HISTORY = 50;

let databasePromise: Promise<Database> | null = null;

function database(): Promise<Database> {
  databasePromise ??= Database.load(DB_URL).catch((error) => {
    // Do not cache a failed connection: the next call retries.
    databasePromise = null;
    throw error;
  });
  return databasePromise;
}

function previewStorage(): Storage | null {
  try {
    return typeof window === "undefined" ? null : window.localStorage;
  } catch {
    return null;
  }
}

async function readValue(key: string): Promise<string | null> {
  if (!isTauri()) {
    return previewStorage()?.getItem(PREFIX + key) ?? null;
  }
  const db = await database();
  const rows = await db.select<{ value: string }[]>(
    "SELECT value FROM kv WHERE key = $1",
    [key],
  );
  return rows[0]?.value ?? null;
}

async function writeValue(key: string, value: string): Promise<void> {
  if (!isTauri()) {
    previewStorage()?.setItem(PREFIX + key, value);
    return;
  }
  const db = await database();
  await db.execute(
    "INSERT INTO kv (key, value, updated_at) VALUES ($1, $2, strftime('%Y-%m-%dT%H:%M:%fZ','now')) " +
      "ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
    [key, value],
  );
}

export async function readJson<T>(key: string): Promise<T | null> {
  const raw = await readValue(key);
  if (raw === null) {
    return null;
  }
  try {
    return JSON.parse(raw) as T;
  } catch {
    return null;
  }
}

export async function writeJson(key: string, value: unknown): Promise<void> {
  await writeValue(key, JSON.stringify(value));
}

export interface HistoryEntry {
  id: number;
  createdAt: string;
  action: string;
  language: string;
  mode: string;
  source: string;
  summary?: string;
}

export async function appendHistory(
  entry: Omit<HistoryEntry, "id" | "createdAt">,
): Promise<void> {
  if (!isTauri()) {
    const storage = previewStorage();
    const entries = storage ? readPreviewHistory(storage) : [];
    entries.unshift({
      ...entry,
      id: entries.reduce((max, item) => Math.max(max, item.id), 0) + 1,
      createdAt: new Date().toISOString(),
    });
    storage?.setItem(HISTORY_KEY, JSON.stringify(entries.slice(0, MAX_HISTORY)));
    return;
  }
  const db = await database();
  await db.execute(
    "INSERT INTO history (action, language, mode, source, summary) VALUES ($1, $2, $3, $4, $5)",
    [entry.action, entry.language, entry.mode, entry.source, entry.summary ?? null],
  );
  await db.execute(
    "DELETE FROM history WHERE id NOT IN (SELECT id FROM history ORDER BY id DESC LIMIT $1)",
    [MAX_HISTORY],
  );
}

export async function readHistory(limit = 20): Promise<HistoryEntry[]> {
  if (!isTauri()) {
    const storage = previewStorage();
    return storage ? readPreviewHistory(storage).slice(0, limit) : [];
  }
  const db = await database();
  const rows = await db.select<
    {
      id: number;
      created_at: string;
      action: string;
      language: string;
      mode: string;
      source: string;
      summary: string | null;
    }[]
  >(
    "SELECT id, created_at, action, language, mode, source, summary FROM history ORDER BY id DESC LIMIT $1",
    [limit],
  );
  return rows.map((row) => ({
    id: row.id,
    createdAt: row.created_at,
    action: row.action,
    language: row.language,
    mode: row.mode,
    source: row.source,
    summary: row.summary ?? undefined,
  }));
}

export async function clearHistory(): Promise<void> {
  if (!isTauri()) {
    previewStorage()?.removeItem(HISTORY_KEY);
    return;
  }
  const db = await database();
  await db.execute("DELETE FROM history");
}

function readPreviewHistory(storage: Storage): HistoryEntry[] {
  try {
    return JSON.parse(storage.getItem(HISTORY_KEY) ?? "[]") as HistoryEntry[];
  } catch {
    return [];
  }
}
