export type TranslationDocumentKind = 'transcript' | 'summary';
export type TranslationKind = TranslationDocumentKind | 'both';

export interface TranslationRow {
  id: string;
  es: string;
  en: string;
  seconds: number | null;
  speaker: string | null;
  review: boolean;
}

export interface TranslationDocument {
  stale: boolean;
  review: boolean;
  rows: TranslationRow[];
}

export interface TranslationJob {
  status: 'running' | 'failed' | 'cancelled' | 'completed' | 'paused';
  kind: TranslationKind;
  done: number;
  total: number;
  message: string;
}

export interface MeetingTranslations {
  transcript: TranslationDocument | null;
  summary: TranslationDocument | null;
  hasSummary: boolean;
  summaryError?: string | null;
  summaryIsEnglish: boolean;
  job: TranslationJob | null;
}

export function translationJobActive(job?: TranslationJob | null): boolean {
  return job?.status === 'running' || job?.status === 'paused';
}

export function formatTranslationTime(seconds: number): string {
  const time = Math.floor(seconds);
  const minutes = Math.floor(time / 60);
  const secondsText = String(time % 60).padStart(2, '0');
  if (minutes < 60) return `${String(minutes).padStart(2, '0')}:${secondsText}`;
  return `${Math.floor(minutes / 60)}:${String(minutes % 60).padStart(2, '0')}:${secondsText}`;
}

function quoteMarkdown(text: string): string {
  return text
    .replace(/[\\`*_{}\[\]()<>#!|~]/g, '\\$&')
    .replace(/^(\s*)([+-])|^(\s*\d{1,9})(\.)(?=\s)/gm, '$1$3\\$2$4');
}

export function translationMarkdown(
  title: string,
  data: Pick<MeetingTranslations, 'transcript' | 'summary' | 'summaryIsEnglish'>,
  language: 'english' | 'both',
  include: TranslationKind = 'both',
): string {
  const parts = [`# ${quoteMarkdown(title.replace(/\s+/g, ' ').trim()) || 'Meeting'}`];
  if (data.transcript && include !== 'summary') {
    parts.push('## Transcript');
    if (data.transcript.stale) parts.push('> Out of date. Saved translation of an earlier transcript.');
    for (const row of data.transcript.rows) {
      const label = [
        row.seconds === null ? null : formatTranslationTime(row.seconds),
        row.speaker && quoteMarkdown(row.speaker),
      ].filter(Boolean).join(' · ');
      if (label) parts.push(`**${label}**`);
      if (language === 'both') parts.push(`**Spanish**  \n${quoteMarkdown(row.es)}`);
      const english = quoteMarkdown(row.en) || '[Translation unavailable]';
      parts.push(language === 'both' ? `**English**  \n${english}` : english);
      if (row.review) parts.push('> Review translation');
    }
  }
  if (data.summary && include !== 'transcript') {
    parts.push('## Summary');
    if (data.summary.stale) parts.push('> Out of date. Saved translation of an earlier summary.');
    if (data.summary.review) parts.push('> Review translation');
    for (const row of data.summary.rows) {
      if (data.summaryIsEnglish) {
        parts.push('**Original English summary**', row.en || row.es);
      } else {
        if (language === 'both') parts.push('**Spanish**', row.es);
        parts.push('**English**', row.en || '[Translation unavailable]');
      }
    }
  }
  return `${parts.filter(Boolean).join('\n\n')}\n`;
}

export function translationExportFileName(title: string): string {
  const safeTitle = title.replace(/[^\p{L}\p{N} -]/gu, ' ').trim().replace(/\s+/g, '-').slice(0, 80);
  return `${safeTitle || 'meeting'}-es-en.md`;
}

export function englishTranscriptText(title: string, document: TranslationDocument): string {
  const parts = [title.replace(/\s+/g, ' ').trim() || 'Meeting'];
  if (document.stale) parts.push('Out of date. Saved translation of an earlier transcript.');
  for (const row of document.rows) {
    const labels = [
      row.seconds === null ? null : formatTranslationTime(row.seconds),
      row.speaker,
    ].filter(Boolean);
    parts.push([
      labels.length > 0 ? labels.join(' · ') : null,
      row.en || '[Translation unavailable]',
      row.review ? '[Review translation]' : null,
    ].filter(Boolean).join('\n'));
  }
  return parts.join('\n\n');
}
