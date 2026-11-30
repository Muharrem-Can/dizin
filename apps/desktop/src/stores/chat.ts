/**
 * Sohbet durumu: mesajlar bellekte (uygulama kapanınca silinir). `ask` soru → `chat_ask` (kaynaklar + akış),
 * `summarize` tek dosya özeti. Akış parçaları `chat-token` olayıyla gelir; eski isteklerin parçaları yok sayılır.
 */
import { create } from "zustand";
import type { ChatThread, ChatTurn, Hit } from "../lib/ipc-contract";
import { call, errorText, on } from "../lib/ipc";

export interface ChatMessage {
  id: number;
  role: "user" | "assistant";
  text: string;
  sources?: Hit[];
  /** Özet modunda özetlenen dosya. */
  fileId?: number;
  streaming?: boolean;
  error?: string | null;
  ms?: number;
  /** Uzun belgede okunan bölüm sayısı. */
  chunks?: number;
}

interface ChatStore {
  messages: ChatMessage[];
  busy: boolean;
  requestId: number;
  /** Kaynak kartına tıklanınca önizlemede açılan dosya. */
  previewId: number | null;
  /** Kalıcı konular (DB). */
  threads: ChatThread[];
  threadId: number | null;
  /** Uzun belge okuma ilerlemesi. */
  progress: { step: number; total: number } | null;
  ask: (question: string) => Promise<void>;
  summarize: (fileId: number, name: string) => Promise<void>;
  askFile: (fileId: number, name: string, question: string) => Promise<void>;
  cancel: () => Promise<void>;
  /** Yeni konu (mesajları temizler; DB'deki konu kalır). */
  clear: () => void;
  setPreview: (id: number | null) => void;
  loadThreads: () => Promise<void>;
  openThread: (id: number) => Promise<void>;
  deleteThread: (id: number) => Promise<void>;
}

let nextId = 1;
let subscribed = false;

export const useChatStore = create<ChatStore>((set, get) => {
  const ensureSubscribed = () => {
    if (subscribed) return;
    subscribed = true;
    void on("chat-progress", (p) => {
      if (p.request_id !== get().requestId) return;
      set({ progress: { step: p.step, total: p.total } });
    });
    void on("chat-token", (tok) => {
      if (tok.request_id !== get().requestId) return;
      set((s) => {
        const last = s.messages[s.messages.length - 1];
        if (!last || last.role !== "assistant" || !last.streaming) return s;
        return { messages: [...s.messages.slice(0, -1), { ...last, text: last.text + tok.delta }] };
      });
    });
  };

  async function run(question: string, fileId: number | null, userText: string) {
    ensureSubscribed();
    const requestId = Date.now();
    const history: ChatTurn[] = get().messages.filter((m) => !m.error && !m.streaming).map((m) => ({ role: m.role, text: m.text }));
    set((s) => ({
      busy: true,
      requestId,
      progress: null,
      messages: [...s.messages, { id: nextId++, role: "user", text: userText, fileId: fileId ?? undefined }, { id: nextId++, role: "assistant", text: "", streaming: true, fileId: fileId ?? undefined }],
    }));
    try {
      const r = await call("chat_ask", { request_id: requestId, question, history, file_id: fileId, thread_id: get().threadId });
      if (get().requestId !== requestId) return;
      set((s) => {
        const last = s.messages[s.messages.length - 1];
        const text = r.mode === "no_ai" ? "" : r.answer || last.text;
        return { busy: false, progress: null, threadId: r.thread_id || s.threadId, messages: [...s.messages.slice(0, -1), { ...last, text, streaming: false, sources: r.sources, ms: r.ms, chunks: r.chunks, error: r.mode === "no_ai" ? "no_ai" : null }] };
      });
      void get().loadThreads();
    } catch (e) {
      if (get().requestId !== requestId) return;
      set((s) => {
        const last = s.messages[s.messages.length - 1];
        return { busy: false, progress: null, messages: [...s.messages.slice(0, -1), { ...last, streaming: false, error: errorText(e) }] };
      });
    }
  }

  return {
    messages: [],
    busy: false,
    requestId: 0,
    previewId: null,
    threads: [],
    threadId: null,
    progress: null,
    ask: (question) => run(question.trim(), null, question.trim()),
    summarize: (fileId, name) => run("", fileId, `Özetle: ${name}`),
    askFile: (fileId, name, question) => run(question.trim(), fileId, `${question.trim()} (${name})`),
    async loadThreads() {
      try { set({ threads: await call("chat_threads", {}) }); } catch { /* mock/eski sürüm */ }
    },
    async openThread(id) {
      if (get().busy) await get().cancel();
      try {
        const rows = await call("chat_thread_messages", { thread_id: id });
        const messages: ChatMessage[] = rows.map((r) => {
          let sources: Hit[] | undefined;
          if (r.sources_json) { try { sources = JSON.parse(r.sources_json) as Hit[]; } catch { sources = undefined; } }
          return { id: nextId++, role: r.role, text: r.text, sources, fileId: r.file_id ?? undefined };
        });
        set({ threadId: id, messages, previewId: null });
      } catch { /* yok say */ }
    },
    async deleteThread(id) {
      try { await call("chat_thread_delete", { thread_id: id }); } catch { /* yok say */ }
      set((s) => ({ threads: s.threads.filter((t) => t.id !== id), ...(s.threadId === id ? { threadId: null, messages: [] } : {}) }));
    },
    async cancel() {
      const id = get().requestId;
      if (!get().busy) return;
      try { await call("chat_cancel", { request_id: id }); } catch { /* yok say */ }
      set((s) => {
        const last = s.messages[s.messages.length - 1];
        if (!last?.streaming) return { busy: false, progress: null };
        return { busy: false, progress: null, messages: [...s.messages.slice(0, -1), { ...last, streaming: false, error: last.text ? null : "cancelled" }] };
      });
    },
    clear: () => set({ messages: [], previewId: null, threadId: null, progress: null }),
    setPreview: (previewId) => set({ previewId }),
  };
});
