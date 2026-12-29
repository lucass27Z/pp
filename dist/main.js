"use strict";
const soundtrackElement = document.getElementById("soundtrack");
const soundToggleElement = document.getElementById("sound-toggle");
if (soundtrackElement instanceof HTMLAudioElement) {
    soundtrackElement.volume = 0.5;
}
function syncSoundToggle() {
    if (!(soundtrackElement instanceof HTMLAudioElement) || !soundToggleElement)
        return;
    const isUnmuted = !soundtrackElement.muted;
    soundToggleElement.setAttribute("aria-pressed", String(isUnmuted));
    soundToggleElement.setAttribute("aria-label", isUnmuted ? "Mute soundtrack" : "Unmute soundtrack");
}
if (soundtrackElement instanceof HTMLAudioElement) {
    soundtrackElement.play().catch(() => { });
}
syncSoundToggle();
if (soundToggleElement) {
    soundToggleElement.addEventListener("click", () => {
        if (!(soundtrackElement instanceof HTMLAudioElement))
            return;
        soundtrackElement.muted = !soundtrackElement.muted;
        soundtrackElement
            .play()
            .catch(() => {
            soundtrackElement.muted = true;
        })
            .finally(syncSoundToggle);
        syncSoundToggle();
    });
}
document.querySelectorAll("[data-hover-video]").forEach((video) => {
    if (!(video instanceof HTMLVideoElement))
        return;
    const card = video.closest(".work-card");
    if (!card)
        return;
    const playVideo = () => {
        void video.play().catch(() => { });
    };
    const resetVideo = () => {
        video.pause();
        video.currentTime = 0;
    };
    card.addEventListener("pointerenter", playVideo);
    card.addEventListener("pointerleave", resetVideo);
    card.addEventListener("focus", playVideo);
    card.addEventListener("blur", resetVideo);
});
// Hand-lettered logo animation (same rhythm as the original anomaly-logo-flip.gif: 30 variations at 10 fps).
const LOGO_FONTS = [
    "Permanent Marker", "Rock Salt", "Caveat Brush", "Gochi Hand", "Nothing You Could Do",
    "Reenie Beanie", "Knewave", "Sedgwick Ave", "Sedgwick Ave Display", "Covered By Your Grace",
    "Kaushan Script", "Yellowtail", "Marck Script", "Damion", "Homemade Apple",
    "Mrs Saint Delafield", "Rubik Wet Paint", "Shadows Into Light", "Just Another Hand", "Zeyada",
];
function buildFrames(count) {
    let seed = 7;
    const rand = () => {
        seed = (seed * 16807) % 2147483647;
        return (seed - 1) / 2147483646;
    };
    const frames = [];
    for (let i = 0; i < count; i++) {
        frames.push({
            font: LOGO_FONTS[i % LOGO_FONTS.length],
            skew: -(4 + rand() * 18),
            rotate: -(2 + rand() * 10),
            scaleX: 0.9 + rand() * 0.4,
            scale: 0.85 + rand() * 0.3,
            weight: rand() > 0.5 ? 700 : 400,
            upper: rand() > 0.35,
        });
    }
    return frames;
}
const logo = document.getElementById("who-logo");
const logoText = logo?.querySelector("span");
if (logoText instanceof HTMLElement) {
    const frames = buildFrames(30);
    let index = 0;
    const show = (frame) => {
        logoText.style.fontFamily = `"${frame.font}", cursive`;
        logoText.style.fontWeight = String(frame.weight);
        logoText.style.transform =
            `rotate(${frame.rotate}deg) skewX(${frame.skew}deg) scale(${frame.scale * frame.scaleX}, ${frame.scale})`;
        logoText.textContent = frame.upper ? "WHO" : "Who";
    };
    show(frames[0]);
    window.setInterval(() => {
        index = (index + 1) % frames.length;
        show(frames[index]);
    }, 100);
}
