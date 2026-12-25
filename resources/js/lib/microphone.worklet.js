/* Runs beside the page, where the browser hands over the microphone's sound a few milliseconds at a time. */

const RATE = 24_000;
/** 40 milliseconds, so that there's little to wait for. */
const LENGTH = 960;

class Microphone extends AudioWorkletProcessor {
    /** How many of the microphone's samples make one of ours. */
    span = sampleRate / RATE;
    /** What's still missing for the next one. */
    missing = this.span;
    sum = 0;
    sound = new Int16Array(LENGTH);
    length = 0;

    process([[samples] = []]) {
        for (const sample of samples ?? []) {
            this.take(sample);
        }

        return true;
    }

    /** Each of ours is the average of the microphone's in its time, so high sounds don't come back as low ones. */
    take(sample) {
        let left = 1;

        while (left > 0) {
            const part = Math.min(left, this.missing);

            this.sum += sample * part;
            this.missing -= part;
            left -= part;

            if (this.missing < 1e-9) {
                this.keep(this.sum / this.span);
                this.missing = this.span;
                this.sum = 0;
            }
        }
    }

    keep(sample) {
        this.sound[this.length] = Math.round(Math.max(-1, Math.min(1, sample)) * 32_767);
        this.length += 1;

        if (this.length === LENGTH) {
            this.port.postMessage(this.sound.buffer, [this.sound.buffer]);
            this.sound = new Int16Array(LENGTH);
            this.length = 0;
        }
    }
}

registerProcessor('microphone', Microphone);
