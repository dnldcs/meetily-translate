import { describe, expect, test } from 'bun:test';
import {
  englishTranscriptText,
  formatTranslationTime,
  translationExportFileName,
  translationJobActive,
  translationMarkdown,
  type MeetingTranslations,
  type TranslationJob,
} from '../../src/components/MeetingDetails/translation-view-data';

const data: Pick<MeetingTranslations, 'transcript' | 'summary' | 'summaryIsEnglish'> = {
  transcript: {
    stale: true,
    review: true,
    rows: Array.from({ length: 205 }, (_, index) => ({
      id: `turn-${index}`,
      es: `Turno ${index}`,
      en: `Turn ${index}`,
      seconds: index === 1 ? null : index * 18.25,
      speaker: index === 0 ? 'Ana * Compras' : null,
      review: index === 1,
    })),
  },
  summary: {
    stale: false,
    review: false,
    rows: [{ id: 'summary', es: '### Tareas\n\n- [x] Listo', en: '### Tasks\n\n- [x] Done',
      speaker: null, seconds: null, review: false }],
  },
  summaryIsEnglish: false,
};

describe('meeting translation view data', () => {
  test('keeps codes and addresses readable while escaping list markers', () => {
    const markdown = translationMarkdown('QA-407', {
      ...data,
      transcript: { ...data.transcript!, rows: [{
        ...data.transcript!.rows[0], en: 'MX-007-B ana+qa@example.org\n- new line\n1. text',
      }] },
    }, 'english', 'transcript');
    expect(markdown).toContain('# QA-407');
    expect(markdown).toContain('MX-007-B ana+qa@example.org\n\\- new line\n1\\. text');
  });

  test('exports every saved row in order, with timing, speaker and original task state', () => {
    const markdown = translationMarkdown('Meeting', data, 'both');
    expect(markdown.match(/\*\*Spanish\*\*  \n/g)).toHaveLength(205);
    expect(markdown.match(/\*\*English\*\*  \n/g)).toHaveLength(205);
    expect(markdown).toContain('**00:00 · Ana \\* Compras**');
    expect(markdown).toContain('**1:02:03**\n\n**Spanish**  \nTurno 204');
    expect(markdown).toContain('**English**  \nTurn 1\n\n> Review translation');
    expect(markdown).toContain('> Out of date.');
    expect(markdown).toContain('### Tareas\n\n- [x] Listo');
    expect(markdown).toContain('### Tasks\n\n- [x] Done');
  });

  test('copies only the selected English document and reuses an English original once', () => {
    const english = translationMarkdown('Meeting', data, 'english', 'summary');
    expect(english).toContain('### Tasks\n\n- [x] Done');
    expect(english).not.toContain('Tareas');
    expect(english).not.toContain('Turn 0');
    const transcript = englishTranscriptText('Meeting', data.transcript!);
    expect(transcript).toContain('00:00 · Ana * Compras\nTurn 0');
    expect(transcript).toContain('1:02:03\nTurn 204');
    expect(transcript).not.toContain('Turno');
    const original = translationMarkdown('Meeting', { ...data, summaryIsEnglish: true }, 'both', 'summary');
    expect(original).toContain('Original English summary');
    expect(original.match(/### Tasks/g)).toHaveLength(1);
    expect(original).not.toContain('Tareas');
  });

  test('formats missing times separately and keeps generated file names local', () => {
    expect(formatTranslationTime(8.8)).toBe('00:08');
    expect(formatTranslationTime(3600)).toBe('1:00:00');
    expect(translationExportFileName('../Reunión: equipo')).toBe('Reunión-equipo-es-en.md');
    expect(translationExportFileName('...')).toBe('meeting-es-en.md');
  });

  test('keeps polling a paused job and stops for terminal statuses', () => {
    const job: TranslationJob = { kind: 'both', status: 'paused', done: 4, total: 5, message: '' };
    expect(translationJobActive(job)).toBe(true);
    for (const status of ['failed', 'cancelled', 'completed'] as const) {
      expect(translationJobActive({ ...job, status })).toBe(false);
    }
    expect(translationJobActive(null)).toBe(false);
  });
});
