export type Chime = () => void;

export const webChime = (): Chime => {
  let context: AudioContext | undefined;
  let playing = 0;

  return () => {
    try {
      context ??= new AudioContext();

      const start = context.currentTime;
      const gain = context.createGain();

      gain.connect(context.destination);
      gain.gain.setValueAtTime(0.0001, start);
      gain.gain.exponentialRampToValueAtTime(0.12, start + 0.01);
      gain.gain.exponentialRampToValueAtTime(0.0001, start + 0.28);

      playing += 1;

      [880, 1320].forEach((hertz, index) => {
        const tone = context!.createOscillator();

        tone.frequency.value = hertz;
        tone.connect(gain);
        tone.start(start + index * 0.09);
        tone.stop(start + 0.3);

        if (index === 1) {
          tone.onended = () => {
            gain.disconnect();
            playing -= 1;

            if (playing === 0) void context?.suspend();
          };
        }
      });

      void context.resume();
    } catch {}
  };
};
