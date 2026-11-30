import { Archive, Code2, File, FileText, Film, Image, Music, Package, Folder } from "lucide-react";
import type { FileKind } from "../lib/ipc-contract";

const MAP: Record<FileKind, { Icon: typeof File; color: string }> = {
  document: { Icon: FileText, color: "#4a8df8" },
  image: { Icon: Image, color: "#2fa872" },
  video: { Icon: Film, color: "#a86ff0" },
  audio: { Icon: Music, color: "#f08a3a" },
  code: { Icon: Code2, color: "#8b8f9a" },
  archive: { Icon: Archive, color: "#b98a4f" },
  installer: { Icon: Package, color: "#d3a12f" },
  other: { Icon: File, color: "#9a9ca6" },
};

/** Dosya türü simgesi (renk tonu türe göre; koyu/açık temada okunur). */
export function FileIcon({ kind, size = 18, className }: { kind: FileKind; size?: number; className?: string }) {
  const { Icon, color } = MAP[kind] ?? MAP.other;
  return <Icon size={size} strokeWidth={1.75} style={{ color }} className={className} aria-hidden />;
}

export function FolderIcon({ size = 18, className }: { size?: number; className?: string }) {
  return <Folder size={size} strokeWidth={1.75} style={{ color: "#5aa0f2" }} className={className} aria-hidden />;
}
