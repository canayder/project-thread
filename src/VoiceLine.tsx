import type { VoiceState } from "./voice";

/** What the microphone is doing, in the line under the page. */
export default function VoiceLine({ state, onFetch }: { state: VoiceState; onFetch: () => void }) {
  switch (state.is) {
    case "listening":
      return <p>Listening. Let go or press again to stop.</p>;
    case "finishing":
      return <p>Writing the last words.</p>;
    case "offered":
      return (
        <button onClick={onFetch} type="button">
          <span>
            {state.failed
              ? "The download stopped. Try again"
              : `Download speech to text, needed once (${Math.round(state.size / 1e6)} MB)`}
          </span>
          <kbd>Ctrl+M</kbd>
        </button>
      );
    case "fetching":
      return <p>Downloading speech to text: {state.percent}%</p>;
    case "ready":
      return <p>Voice is ready. Hold Ctrl+M or the microphone and talk.</p>;
    case "problem":
      return <p className="error">{state.text}</p>;
    default:
      return null;
  }
}
