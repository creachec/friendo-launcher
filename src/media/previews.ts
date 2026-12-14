import { galleryPreview, type GalleryPreview } from "../api/tauri";
import type { MediaGalleryItem } from "../types";

// Only visible cards enqueue work. Two native jobs at most, with shared requests
// across the home shelf and the gallery. Never store image bytes in JS.
type Job = { item: MediaGalleryItem; listeners: Set<(p: GalleryPreview | null) => void>; started: boolean };
const jobs = new Map<string, Job>();
let active = 0;
function pump() {
  for (const [key, job] of jobs) {
    if (active >= 2) break;
    if (job.started) continue;
    active++;
    job.started = true;
    void galleryPreview(job.item.filePath).then((result) => {
      for (const fn of job.listeners) fn(result);
    }).finally(() => {
      jobs.delete(key);
      active--;
      pump();
    });
  }
}

export function requestPreview(item: MediaGalleryItem, ready: (p: GalleryPreview | null) => void) {
  const key = [item.filePath, item.createdAt, item.sizeBytes].join("|");
  const job = jobs.get(key) ?? { item, listeners: new Set(), started: false };
  job.listeners.add(ready);
  jobs.set(key, job);
  pump();
  return () => {
    job.listeners.delete(ready);
    if (!job.listeners.size && !job.started) jobs.delete(key);
  };
}

export function isPicture(item: MediaGalleryItem) {
  return item.kind === "photo" || item.kind === "screenshot";
}
