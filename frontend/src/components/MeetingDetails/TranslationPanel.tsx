"use client";

import { useCallback, useEffect, useRef, useState } from 'react';
import { useVirtualizer } from '@tanstack/react-virtual';
import { invoke } from '@tauri-apps/api/core';
import { ArrowLeft, Copy, Download, Languages, RefreshCw, Trash2 } from 'lucide-react';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { cn } from '@/lib/utils';
import {
  englishTranscriptText,
  formatTranslationTime,
  translationExportFileName,
  translationJobActive,
  translationMarkdown,
  type MeetingTranslations,
  type TranslationDocument,
  type TranslationDocumentKind,
  type TranslationJob,
  type TranslationKind,
} from './translation-view-data';

const DOCUMENTS = [
  { key: 'transcript', label: 'Transcript' },
  { key: 'summary', label: 'Summary' },
] as const;
const LANGUAGES = [
  { key: 'spanish', label: 'Spanish' },
  { key: 'english', label: 'English' },
  { key: 'both', label: 'Both' },
] as const;
type TranslationLanguage = 'english' | 'both';

interface TranslationPanelProps {
  meetingId: string;
  title: string;
  open: boolean;
  document: TranslationDocumentKind;
  onDocumentChange: (value: TranslationDocumentKind) => void;
  onShowOriginal: (document: TranslationDocumentKind) => void;
  onSeek?: (seconds: number) => void;
  transcriptCount: number;
  sourceRevision: number;
  summaryBusy: boolean;
  unsavedEdits: boolean;
  onPrepareEnglishSummary: () => void;
}

function LanguageOptions<T extends string>({
  label, value, options, onChange,
}: {
  label: string;
  value: string;
  options: readonly { key: T; label: string }[];
  onChange: (value: T) => void;
}) {
  return (
    <div role="group" aria-label={label} className="inline-flex w-fit rounded-lg bg-slate-100 p-1">
      {options.map(option => (
        <button
          key={option.key}
          type="button"
          aria-pressed={value === option.key}
          className={cn(
            'rounded-md px-3 py-1.5 text-xs font-medium text-slate-600 hover:text-slate-950',
            value === option.key && 'bg-white text-blue-700 shadow-sm',
          )}
          onClick={() => onChange(option.key)}
        >
          {option.label}
        </button>
      ))}
    </div>
  );
}

function TranscriptTranslation({
  document, language, onSeek,
}: {
  document: TranslationDocument;
  language: TranslationLanguage;
  onSeek?: (seconds: number) => void;
}) {
  const scroller = useRef<HTMLDivElement>(null);
  const virtualizer = useVirtualizer({
    count: document.rows.length,
    getScrollElement: () => scroller.current,
    getItemKey: index => document.rows[index].id,
    estimateSize: () => language === 'both' ? 150 : 100,
    overscan: 6,
  });
  useEffect(() => {
    virtualizer.measure();
  }, [language, virtualizer]);

  return (
    <div ref={scroller} className="min-h-0 flex-1 overflow-auto" tabIndex={0} aria-label="Translated transcript">
      <ol className="relative mx-auto max-w-4xl" style={{ height: virtualizer.getTotalSize() }}>
        {virtualizer.getVirtualItems().map(item => {
          const row = document.rows[item.index];
          const seconds = row.seconds;
          const time = seconds === null ? null : formatTranslationTime(seconds);
          return (
            <li
              key={item.key}
              data-index={item.index}
              ref={virtualizer.measureElement}
              className="absolute inset-x-0 px-4 sm:px-8"
              style={{ transform: `translateY(${item.start}px)` }}
            >
              <article className="grid gap-2 border-b border-slate-200 py-4 sm:grid-cols-[7rem_minmax(0,1fr)]">
                <div className="flex items-baseline gap-2 text-xs text-slate-500 sm:block">
                  {time && <span className="font-mono tabular-nums">{time}</span>}
                  {row.speaker && <span className="break-words sm:mt-2 sm:block">{row.speaker}</span>}
                </div>
                <div className="min-w-0 space-y-2 break-words text-sm leading-relaxed">
                  {language === 'both' && <p lang="es" className="whitespace-pre-wrap text-slate-500">{row.es}</p>}
                  {onSeek && seconds !== null ? (
                    <button type="button" lang="en"
                      title={`Seek recording to ${time}`}
                      aria-label={`Seek recording to ${time}. ${row.en}`}
                      className="block whitespace-pre-wrap rounded text-left text-blue-900 hover:underline"
                      onClick={() => onSeek(seconds)}
                    >
                      {row.en || 'Translation unavailable'}
                    </button>
                  ) : <p lang="en" className="whitespace-pre-wrap text-slate-900">{row.en || 'Translation unavailable'}</p>}
                  {row.review && <p className="text-xs font-medium text-amber-800">Review translation</p>}
                </div>
              </article>
            </li>
          );
        })}
      </ol>
    </div>
  );
}

function SummaryMarkdown({ children, lang }: { children: string; lang: 'en' | 'es' }) {
  return (
    <div lang={lang} className="prose prose-slate prose-sm max-w-none break-words prose-headings:font-semibold">
      <ReactMarkdown
        remarkPlugins={[remarkGfm]}
        skipHtml
        components={{
          img: ({ alt }) => <span>{alt}</span>,
          a: ({ children, href }) => <span title={href} className="text-blue-700 underline">{children}</span>,
        }}
      >
        {children}
      </ReactMarkdown>
    </div>
  );
}

export function TranslationPanel({
  meetingId, title, open, document, onDocumentChange, onShowOriginal, onSeek,
  transcriptCount, sourceRevision, summaryBusy, unsavedEdits, onPrepareEnglishSummary,
}: TranslationPanelProps) {
  const [data, setData] = useState<MeetingTranslations | null>(null);
  const [job, setJob] = useState<TranslationJob | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [language, setLanguage] = useState<TranslationLanguage>('english');
  const [selectedKind, setSelectedKind] = useState<TranslationKind | null>(null);
  const [pending, setPending] = useState(false);
  const [checkingStatus, setCheckingStatus] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState<TranslationDocumentKind | null>(null);
  const [exporting, setExporting] = useState(false);
  const revision = useRef(0);
  const mutation = useRef(false);
  const heading = useRef<HTMLHeadingElement>(null);
  const active = translationJobActive(job);

  const read = useCallback(async () => {
    const request = ++revision.current;
    try {
      const result = await invoke<MeetingTranslations>('translation_read', { meetingId });
      if (request !== revision.current) return;
      setData(result);
      setJob(result.job);
      setCheckingStatus(false);
    } catch (err) {
      if (request === revision.current) setError(`Could not load translations. ${String(err)}`);
    }
  }, [meetingId]);

  useEffect(() => {
    if (open) heading.current?.focus();
    else setConfirmDelete(null);
  }, [open]);

  useEffect(() => {
    if (open) void read();
    return () => { revision.current++; };
  }, [open, sourceRevision, read]);

  useEffect(() => {
    if (!active || checkingStatus) return;
    let stopped = false;
    let timer: ReturnType<typeof setTimeout>;
    const poll = async () => {
      const version = revision.current;
      try {
        const result = await invoke<TranslationJob | null>('translation_status', { meetingId });
        if (stopped) return;
        if (version === revision.current) {
          if (!translationJobActive(result)) {
            setError(null);
            setJob(result);
            await read();
            return;
          }
          setJob(result);
        }
        timer = setTimeout(poll, 900);
      } catch (err) {
        if (stopped) return;
        setError(`Could not check progress. ${String(err)}`);
        setCheckingStatus(true);
      }
    };
    timer = setTimeout(poll, 900);
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [active, checkingStatus, meetingId, read]);

  const run = async (command: 'translation_start' | 'translation_cancel' | 'translation_delete', kind?: TranslationKind) => {
    if (mutation.current) return;
    if (command === 'translation_start' && (unsavedEdits || summaryBusy || !kind)) return;
    mutation.current = true;
    setPending(true);
    setError(null);
    setConfirmDelete(null);
    try {
      await invoke(command, kind ? { meetingId, kind } : { meetingId });
      if (command === 'translation_start' && kind && kind !== 'both') onDocumentChange(kind);
      await read();
    } catch (err) {
      setError(String(err));
    } finally {
      mutation.current = false;
      setPending(false);
    }
  };

  if (!open) return null;

  const hasTranscript = transcriptCount > 0;
  const canTranslateSummary = !!data?.hasSummary && !data.summaryError && !data.summaryIsEnglish;
  const canRunBoth = hasTranscript && canTranslateSummary;
  const choices: { key: TranslationKind; label: string }[] = [];
  if (hasTranscript) choices.push(DOCUMENTS[0]);
  if (canTranslateSummary) choices.push(DOCUMENTS[1]);
  if (canRunBoth) choices.push({ key: 'both', label: 'Both' });
  const kind = choices.find(option => option.key === selectedKind)?.key
    ?? (canRunBoth ? 'both' : choices[0]?.key);
  const selectedDoc = data?.[document];
  const currentEnglishSummary = document === 'summary' && data?.summaryIsEnglish;
  const canDelete = selectedDoc && !currentEnglishSummary;
  const anyDocument = !!(data?.transcript || data?.summary);
  const matchingDocuments = data && (kind === 'both' ? [data.transcript, data.summary] :
    kind ? [data[kind]] : []);
  const hasCompleteResult = matchingDocuments?.length && matchingDocuments.every(Boolean);
  const retry = job && job.kind === kind && ['cancelled', 'failed'].includes(job.status);
  const buttonLabel = active ? 'Translating…' : retry ? 'Retry translation' :
    hasCompleteResult ? 'Refresh translation' : 'Translate to English';

  const copyEnglish = async () => {
    if (!data || !selectedDoc) return;
    try {
      const text = document === 'transcript'
        ? englishTranscriptText(title, selectedDoc)
        : translationMarkdown(title, data, 'english', 'summary');
      await navigator.clipboard.writeText(text);
      toast.success('English copied');
    } catch {
      toast.error('Could not copy English');
    }
  };

  const exportBilingual = async () => {
    if (!data || !anyDocument || exporting) return;
    setExporting(true);
    try {
      const saved = await invoke<boolean>('translation_export', {
        fileName: translationExportFileName(title),
        markdown: translationMarkdown(title, data, 'both'),
      });
      if (saved) toast.success('Bilingual Markdown exported');
    } catch {
      toast.error('Could not export Markdown');
    } finally {
      setExporting(false);
    }
  };

  return (
    <section aria-label="Meeting translation" className="flex min-h-0 min-w-0 flex-1 flex-col bg-white">
      <header className="max-h-[60%] shrink-0 overflow-auto border-b border-slate-200 bg-white">
        <div className="mx-auto max-w-4xl space-y-3 px-4 py-4 sm:px-8">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex min-w-0 items-center gap-3">
              <Button size="icon" variant="ghost" aria-label="Back to original meeting" onClick={() => onShowOriginal(document)}>
                <ArrowLeft />
              </Button>
              <div className="min-w-0">
                <h1 ref={heading} tabIndex={-1} className="text-base font-semibold text-slate-900 focus:outline-none">Meeting translation</h1>
                <p className="truncate text-xs text-slate-500">{title}</p>
              </div>
            </div>
            <LanguageOptions label="Reading language" value={language} options={LANGUAGES}
              onChange={value => value === 'spanish' ? onShowOriginal(document) : setLanguage(value)} />
          </div>
          {error && (
            <div role="alert" className="flex flex-wrap items-center gap-2 rounded-md bg-red-50 px-3 py-2 text-xs text-red-800">
              <p className="min-w-0 flex-1 break-words">{error}</p>
              <Button size="sm" variant="ghost" onClick={() => {
                setError(null);
                void read();
              }}>Check status</Button>
            </div>
          )}
          {!data && !error && <p role="status" className="text-sm text-slate-500">Loading translations…</p>}
          {data && choices.length > 0 && (
            <div className="flex flex-wrap items-center gap-2 rounded-xl border border-blue-100 bg-blue-50/60 px-3 py-2">
              <select
                aria-label="Translate documents"
                value={kind}
                disabled={active || pending}
                onChange={event => setSelectedKind(event.target.value as TranslationKind)}
                className="h-8 rounded-md border border-blue-200 bg-white px-2 text-xs font-medium text-slate-800"
              >
                {choices.map(choice => <option key={choice.key} value={choice.key}>{choice.label}</option>)}
              </select>
              <Button size="sm" variant="blue" onClick={() => void run('translation_start', kind)}
                disabled={pending || active || unsavedEdits || summaryBusy}>
                {hasCompleteResult ? <RefreshCw /> : <Languages />}
                {buttonLabel}
              </Button>
              <span className="text-xs text-slate-600">Local · Ollama qwen3.5:9b</span>
            </div>
          )}
          {unsavedEdits && (
            <div className="flex flex-wrap items-center gap-2 text-xs text-amber-800">
              <p role="status">Save your changes in the original summary before translating.</p>
              <Button size="sm" variant="ghost" onClick={() => onShowOriginal('summary')}>Open original summary</Button>
            </div>
          )}
          {summaryBusy && <p role="status" className="text-xs text-slate-600">Wait for summary generation to finish.</p>}
          {!summaryBusy && data?.summaryError && (
            <p role="status" className="text-xs text-amber-800">{data.summaryError} Open the original summary to review it.</p>
          )}
          {job && job.status !== 'completed' && (
            <div role="status" className="flex flex-wrap items-center gap-2 text-xs text-slate-700">
              {active && (
                <progress
                  className="h-1.5 w-24 accent-blue-600 sm:w-36"
                  aria-label="Translation progress"
                  max={Math.max(job.total, 1)}
                  value={job.total ? job.done : undefined}
                />
              )}
              <span className="min-w-0 flex-1 break-words">
                {job.message || `Translation ${job.status}`}
                {job.total > 0 && ` (${job.done}/${job.total})`}
                {job.status === 'failed' && ' Check that Ollama is running with qwen3.5:9b available locally.'}
              </span>
              {active && <Button size="sm" variant="outline" disabled={pending}
                onClick={() => void run('translation_cancel')}>Cancel</Button>}
            </div>
          )}
          <div className="flex flex-wrap items-center justify-between gap-2">
            <LanguageOptions label="Translated document" value={document} options={DOCUMENTS}
              onChange={value => { setConfirmDelete(null); onDocumentChange(value); }} />
            <div className="flex flex-wrap items-center gap-1.5">
              {selectedDoc && <Button size="sm" variant="outline" onClick={() => void copyEnglish()}><Copy />Copy English</Button>}
              {anyDocument && <Button size="sm" variant="outline" disabled={exporting} onClick={() => void exportBilingual()}>
                <Download /> {data?.transcript || !data?.summaryIsEnglish ? 'Export bilingual' : 'Export Markdown'}
              </Button>}
              {canDelete && (
                <Button size="sm" variant="ghost" className="text-red-700" disabled={active || pending}
                  aria-label={`Delete English ${document}`} title={`Delete English ${document}`}
                  onClick={() => setConfirmDelete(document)}><Trash2 /></Button>
              )}
            </div>
          </div>
          {confirmDelete && (
            <div role="group" aria-label="Confirm deletion" className="flex flex-wrap items-center gap-2 rounded bg-red-50 px-3 py-2 text-xs text-red-800">
              <span>Delete the English {confirmDelete} from this meeting?</span>
              <Button size="sm" variant="destructive" disabled={active || pending}
                onClick={() => void run('translation_delete', confirmDelete)}>Delete English</Button>
              <Button size="sm" variant="ghost" onClick={() => setConfirmDelete(null)}>Keep</Button>
            </div>
          )}
          {selectedDoc?.stale && (
            <div className="flex flex-wrap items-center gap-2 rounded bg-amber-50 px-3 py-2 text-xs text-amber-900">
              <p role="status" className="min-w-0 flex-1">
                <strong>Out of date.</strong> This translation uses an earlier saved {document}.
              </p>
              {choices.some(choice => choice.key === document) && (
                <Button size="sm" variant="outline" disabled={pending || active || unsavedEdits || summaryBusy}
                  onClick={() => {
                    setSelectedKind(document);
                    void run('translation_start', document);
                  }}>
                  <RefreshCw /> Refresh {document}
                </Button>
              )}
            </div>
          )}
          {selectedDoc?.review && !selectedDoc.stale && (
            <p className="rounded bg-amber-50 px-3 py-2 text-xs text-amber-900">Review the English wording against the original.</p>
          )}
        </div>
      </header>
      {document === 'transcript' && selectedDoc && (
        <TranscriptTranslation document={selectedDoc} language={language} onSeek={selectedDoc.stale ? undefined : onSeek} />
      )}
      {document === 'summary' && selectedDoc && (
        <div className="min-h-0 flex-1 overflow-auto">
          <div className="mx-auto max-w-4xl space-y-6 px-4 py-5 sm:px-8">
            {selectedDoc.rows.map(row => (
              <div key={row.id} className="space-y-6">
                {language === 'both' && !currentEnglishSummary && (
                  <div>
                    <h2 className="mb-3 text-xs font-semibold uppercase tracking-wide text-slate-500">Spanish summary</h2>
                    <SummaryMarkdown lang="es">{row.es}</SummaryMarkdown>
                  </div>
                )}
                <div>
                  <h2 className="mb-3 text-xs font-semibold uppercase tracking-wide text-blue-700">
                    {currentEnglishSummary ? 'Original English summary' : 'Translated English summary'}
                  </h2>
                  <SummaryMarkdown lang="en">{row.en || (currentEnglishSummary ? row.es : 'Translation unavailable')}</SummaryMarkdown>
                </div>
              </div>
            ))}
          </div>
        </div>
      )}
      {!selectedDoc && data && (
        <div className="min-h-0 flex-1 overflow-auto px-4 py-8 text-center text-sm text-slate-600">
          <p>{document === 'summary' && !data.hasSummary ? 'This meeting has no saved summary.' :
            active ? 'Your translation will appear here when it finishes.' : `No English ${document} yet.`}</p>
          {document === 'summary' && !data.hasSummary && hasTranscript && (
            <Button size="sm" variant="outline" className="mt-3" disabled={summaryBusy || active || unsavedEdits}
              onClick={onPrepareEnglishSummary}>Generate English summary</Button>
          )}
        </div>
      )}
    </section>
  );
}
