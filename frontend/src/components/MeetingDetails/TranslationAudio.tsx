"use client";

import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { Headphones } from 'lucide-react';
import { forwardRef, useEffect, useImperativeHandle, useRef, useState } from 'react';
import { Button } from '@/components/ui/button';
import { toast } from 'sonner';

export interface TranslationAudioRef {
  seek: (seconds: number) => void;
}

export const TranslationAudio = forwardRef<TranslationAudioRef, { meetingId: string; audioRevision: unknown }>(
  function TranslationAudio({ meetingId, audioRevision }, ref) {
    const element = useRef<HTMLAudioElement>(null);
    const pendingSeek = useRef<number | null>(null);
    const [url, setUrl] = useState<string | null>(null);
    const [requested, setRequested] = useState(false);
    const [failed, setFailed] = useState(false);

    useEffect(() => {
      pendingSeek.current = null;
      setRequested(false);
      setFailed(false);
      setUrl(null);
    }, [meetingId, audioRevision]);

    useEffect(() => {
      if (!requested) return;
      let active = true;
      void invoke<string | null>('translation_audio_path', { meetingId })
        .then(path => {
          if (!active) return;
          if (path) setUrl(convertFileSrc(path));
          else setFailed(true);
        })
        .catch(() => {
          if (active) setFailed(true);
        });
      return () => { active = false; };
    }, [meetingId, requested, audioRevision]);

    useImperativeHandle(ref, () => ({
      seek(seconds: number) {
        if (failed) {
          toast.error('Recording unavailable');
        } else if (element.current && element.current.readyState >= HTMLMediaElement.HAVE_METADATA) {
          element.current.currentTime = seconds;
        } else {
          pendingSeek.current = seconds;
          setRequested(true);
        }
      },
    }), [failed]);

    if (failed) {
      return <p className="px-4 py-2 text-xs text-gray-500">Recording unavailable</p>;
    }
    if (!requested) {
      return (
        <Button size="sm" variant="ghost" onClick={() => setRequested(true)}>
          <Headphones /> Load recording
        </Button>
      );
    }
    if (!url) return <p role="status" className="px-4 py-2 text-xs text-gray-500">Loading recording…</p>;

    return (
      <audio
        ref={element}
        src={url}
        controls
        aria-label="Meeting recording"
        preload="metadata"
        className="h-9 w-full max-w-2xl"
        onError={() => setFailed(true)}
        onLoadedMetadata={() => {
          if (element.current && pendingSeek.current !== null) {
            element.current.currentTime = pendingSeek.current;
            pendingSeek.current = null;
          }
        }}
      />
    );
  }
);
