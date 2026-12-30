
type Lang = "pt-BR" | "en" | "ja";

interface Translations {
  tagline: string;
  logoAria: string;
  workAria: string;
  makersKicker: string;
  card1Number: string;
  card1Title: string;
  card1Copy: string;
  card1Action: string;
  card2Number: string;
  card2Title: string;
  card2Copy: string;
  card2Action: string;
  card3Number: string;
  card3Title: string;
  card3Copy: string;
  card3Action: string;
  muteLabel: string;
  unmuteLabel: string;
  langSwitchAria: string;
}

const TRANSLATIONS: Record<Lang, Translations> = {
  "pt-BR": {
    tagline: "Testar, usar e agir.",
    logoAria: "Variações do logo WHO",
    workAria: "Projetos da WHO",
    makersKicker: "Criado por",
    card1Number: "01 / Sobre",
    card1Title: "Base",
    card1Copy: "Ao vivo e real.",
    card1Action: "Iniciar",
    card2Number: "02 / Localização",
    card2Title: "Rio de Janeiro",
    card2Copy: "Minha mesa é o oceano, e estou sempre por perto.",
    card2Action: "Seguir",
    card3Number: "03 / Parcerias",
    card3Title: "Vamos conectar",
    card3Copy: "Fazemos parcerias com pessoas incríveis fazendo coisas incríveis.",
    card3Action: "Fale com nossa equipe",
    muteLabel: "Silenciar trilha sonora",
    unmuteLabel: "Ativar trilha sonora",
    langSwitchAria: "Selecionar idioma",
  },
  en: {
    tagline: "Test, use, and act.",
    logoAria: "WHO logo variations",
    workAria: "WHO work",
    makersKicker: "Created by",
    card1Number: "01 / About",
    card1Title: "Base",
    card1Copy: "Live and real.",
    card1Action: "Play",
    card2Number: "02 / Location",
    card2Title: "Rio de Janeiro",
    card2Copy: "My desk is the ocean, and I'm always around.",
    card2Action: "Follow",
    card3Number: "03 / Partnerships",
    card3Title: "Let's connect",
    card3Copy: "We partner with incredible people doing incredible things.",
    card3Action: "Talk to our team",
    muteLabel: "Mute soundtrack",
    unmuteLabel: "Unmute soundtrack",
    langSwitchAria: "Select language",
  },
  ja: {
    tagline: "試し、使い、動く。",
    logoAria: "WHOロゴのバリエーション",
    workAria: "WHOのワーク",
    makersKicker: "制作",
    card1Number: "01 / 概要",
    card1Title: "ベース",
    card1Copy: "ライブで、リアル。",
    card1Action: "スタート",
    card2Number: "02 / ロケーション",
    card2Title: "リオデジャネイロ",
    card2Copy: "海が私のデスク。いつもすぐそばにいます。",
    card2Action: "フォロー",
    card3Number: "03 / パートナーシップ",
    card3Title: "つながりましょう",
    card3Copy: "素晴らしいことを成し遂げる素晴らしい人々とともに歩みます。",
    card3Action: "チームに相談する",
    muteLabel: "サウンドをオフにする",
    unmuteLabel: "サウンドをオンにする",
    langSwitchAria: "言語を選択",
  },
};

const LANG_STORAGE_KEY = "who-lang";
let currentLang: Lang = "en";

function isLang(value: string | null): value is Lang {
  return value === "pt-BR" || value === "en" || value === "ja";
}

function readStoredLang(): Lang {
  try {
    const stored = window.localStorage.getItem(LANG_STORAGE_KEY);
    if (isLang(stored)) return stored;
  } catch {
    // Ignore storage errors (private mode / blocked storage).
  }
  return "en";
}

const soundtrackElement = document.getElementById("soundtrack");
const soundToggleElement = document.getElementById("sound-toggle");
const langSwitchElement = document.getElementById("lang-switch");
const langButtons = document.querySelectorAll<HTMLButtonElement>(".lang-option[data-lang]");
const whoLogoElement = document.getElementById("who-logo");
const workSectionElement = document.getElementById("work-section");

if (soundtrackElement instanceof HTMLAudioElement) {
  soundtrackElement.volume = 0.5;
}

function syncSoundToggle(): void {
  if (!(soundtrackElement instanceof HTMLAudioElement) || !soundToggleElement) return;
  const isUnmuted = !soundtrackElement.muted;
  const t = TRANSLATIONS[currentLang];
  soundToggleElement.setAttribute("aria-pressed", String(isUnmuted));
  soundToggleElement.setAttribute("aria-label", isUnmuted ? t.muteLabel : t.unmuteLabel);
}

function applyLanguage(lang: Lang, persist: boolean): void {
  currentLang = lang;
  const t = TRANSLATIONS[lang];
  document.documentElement.lang = lang;

  document.querySelectorAll<HTMLElement>("[data-i18n]").forEach((el) => {
    const key = el.dataset.i18n as keyof Translations | undefined;
    if (key && key in t) {
      el.textContent = t[key];
    }
  });

  if (whoLogoElement) {
    whoLogoElement.setAttribute("aria-label", t.logoAria);
  }
  if (workSectionElement) {
    workSectionElement.setAttribute("aria-label", t.workAria);
  }
  if (langSwitchElement) {
    langSwitchElement.setAttribute("aria-label", t.langSwitchAria);
  }

  langButtons.forEach((btn) => {
    btn.setAttribute("aria-pressed", String(btn.dataset.lang === lang));
  });

  syncSoundToggle();

  if (persist) {
    try {
      window.localStorage.setItem(LANG_STORAGE_KEY, lang);
    } catch {
      // Ignore storage errors.
    }
  }
}

langButtons.forEach((btn) => {
  btn.addEventListener("click", () => {
    const next = btn.dataset.lang ?? null;
    if (isLang(next)) {
      applyLanguage(next, true);
    }
  });
});

if (soundtrackElement instanceof HTMLAudioElement) {
  soundtrackElement.play().catch(() => {});
}
applyLanguage(readStoredLang(), false);

if (soundToggleElement) {
  soundToggleElement.addEventListener("click", () => {
    if (!(soundtrackElement instanceof HTMLAudioElement)) return;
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
  if (!(video instanceof HTMLVideoElement)) return;
  const card = video.closest(".work-card");
  if (!card) return;
  const playVideo = () => {
    void video.play().catch(() => {});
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


// Hand-lettered logo animation (30 variations at 4 fps).
const LOGO_FONTS = [
  "Permanent Marker", "Rock Salt", "Caveat Brush", "Gochi Hand", "Nothing You Could Do",
  "Reenie Beanie", "Knewave", "Sedgwick Ave", "Sedgwick Ave Display", "Covered By Your Grace",
  "Kaushan Script", "Yellowtail", "Marck Script", "Damion", "Homemade Apple",
  "Mrs Saint Delafield", "Rubik Wet Paint", "Shadows Into Light", "Just Another Hand", "Zeyada",
];

interface LogoFrame {
  font: string;
  skew: number;
  rotate: number;
  scaleX: number;
  scale: number;
  weight: number;
  upper: boolean;
}

function buildFrames(count: number): LogoFrame[] {
  let seed = 7;
  const rand = (): number => {
    seed = (seed * 16807) % 2147483647;
    return (seed - 1) / 2147483646;
  };
  const frames: LogoFrame[] = [];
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
  const show = (frame: LogoFrame): void => {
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
  }, 250);
}
