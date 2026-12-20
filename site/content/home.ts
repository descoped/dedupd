import type { Home } from './home-types'

// The landing page's words. components/landing.tsx decides how they look.
// Every statement here was checked against the code (the commands, the
// numbers, what is planned and what is untested); change one only after
// checking it again.
export const home: Home = {
  hero: {
    eyebrow: 'For people who run AI models on a Mac',
    title: 'Every model on your Mac, stored once',
    lead: 'Ollama, LM Studio and the Hugging Face tools each keep their own copy of a model. dedupd keeps one copy and gives each app a clone of it, so a model that three apps use takes the space of one.',
    primary: 'Download for macOS',
    secondary: 'See how it works',
    note: 'Free and open source. Needs macOS 26 on a Mac with Apple silicon.',
  },
  problem: {
    heading: 'The same model fills your disk once for every app',
    paragraphs: [
      'Ollama, LM Studio and the Hugging Face cache each keep their downloads in a folder of their own, and none of them can see the others. Try one model in all three and it sits on your disk three times. Hugging Face can also remove a model, and then you may find you kept no copy at all.',
      'dedupd sits beside your apps and Hugging Face. It downloads a model once, keeps it, and places the file each app expects.',
    ],
    example: {
      model: 'A 16 GB model',
      gb: 16,
      apps: ['Ollama', 'LM Studio', 'HF cache'],
      caption:
        'Example: three apps need the same 16 GB model. Without dedupd the disk holds 48 GB. With dedupd it holds 16 GB.',
    },
  },
  how: {
    heading: 'How dedupd keeps one copy and shares it with every app',
    intro: 'Adding a model takes one step from you and two from dedupd.',
    steps: [
      {
        heading: 'You pick a model',
        text: 'Search Hugging Face from inside dedupd or paste a link. dedupd downloads the files once, resumes after an interruption, and checks every file against its published checksum.',
      },
      {
        heading: 'dedupd stores it once',
        text: "The files go into the store, a folder on your disk that keeps each file a single time. If an app already holds a model, dedupd adopts it without changing the app's files.",
      },
      {
        heading: 'Each app you tick gets a clone',
        text: 'To activate a model is to put a clone where an app looks for its models. The app sees an ordinary file and needs no setting.',
      },
    ],
    clone:
      "A clone is a second file that shares its data with the first. Your apps see a full-size file, but APFS, the Mac's file system, stores the data once. If an app changes its file, only the changed parts take new space.",
  },
  tour: [
    {
      id: 'download',
      heading: 'Find a model once and every app can use it',
      paragraphs: [
        'Discover searches Hugging Face from inside dedupd, and each result says whether you already have the model and whether it fits your Mac. You press Download once, and dedupd activates the model in each app you ticked.',
        "Point the Hugging Face tools at dedupd's local address with one setting, and what they download is stored once. Ollama has no such setting, so dedupd places models into it.",
      ],
      detail: 'Paste huggingface.co/org/name into the menu bar panel and press Return to open that model in Discover.',
    },
    {
      id: 'fit',
      heading: 'You learn what runs on this Mac before anything is placed',
      paragraphs: [
        'dedupd reads your chip and how much memory macOS lets the GPU use, and compares that with the size of each model. It shades the row green, orange or red for fits, tight or too large.',
        'It also knows which app takes which format, and says in one sentence why an app cannot run a model. GGUF and MLX are two ways of packaging a model, and a 4-bit version is a smaller, lower-precision copy of one. These answers are estimates from file sizes, because dedupd does not load a model to try it.',
      ],
      detail: 'The Runs here column reads Bionic · Ollama, Tight, Too large or Needs GGUF/MLX.',
    },
    {
      id: 'safe',
      heading: 'dedupd looks at a model before it fetches the weights',
      paragraphs: [
        "Anyone can publish a model, and some files can run code when an app loads them. dedupd reads file names, headers and chat templates first, asks Hugging Face for its own scan result, and uses ClamAV if you have installed it and set it up in dedupd. This check never runs a file or opens the weights, the large files that hold the model itself.",
        'If it finds something no ordinary model has, the download stops before the weights are fetched. Only you can override a stop, in the app, after two confirmation sheets and your login password. A clean result says what was covered and never that a model is safe.',
        'If the virus scanner finds malware in a stored file, the file stays in the store and no app gets the model.',
      ],
      detail: 'A stopped download reads Needs attention and names each finding in words.',
    },
    {
      id: 'keep',
      heading: 'Your models stay when Hugging Face is down',
      paragraphs: [
        'dedupd keeps what you download, together with the answers Hugging Face gave for it. If Hugging Face is unreachable or removes an open model, your tools still get the stored copy through the local address.',
        'Archive moves one model to another disk and frees its space on your Mac. dedupd reads the copy on that disk back and checks it before anything leaves, and Restore brings the model home.',
      ],
      detail: 'The Library marks a removed model as Gone from Hugging Face.',
    },
    {
      id: 'control',
      heading: 'Nothing is deleted until you have seen the list',
      paragraphs: [
        'Every command that removes files lists them first, and the app asks you to confirm in a sheet. On the command line you add --apply. Placing a model never overwrites a file an app already has.',
        "dedupd runs as a background service, and the app has a menu bar icon, so downloads continue when you close the window. Activity records each activation, archive and delete in a sentence. The one automatic change to an app's files is swapping a duplicate for an identical clone.",
      ],
      detail: 'Clean up lists each file before it deletes one.',
    },
  ],
  apps: {
    heading: 'dedupd works with Ollama, LM Studio and the Hugging Face tools',
    intro: 'Each tool keeps its own folder, and dedupd fills it with clones of the stored file.',
    items: [
      {
        name: 'Ollama',
        text: 'Gets GGUF models as clones. A 4‑bit or 8‑bit MLX model runs there too, for about 108 MB of new disk in one test with a 16 GB model.',
      },
      {
        name: 'LM Studio and Bionic',
        text: 'Two apps that share one models folder. They get models placed there. Neither can be pointed at dedupd, so dedupd adopts what they download afterwards.',
      },
      {
        name: 'Hugging Face cache',
        text: 'Is filled for the Hugging Face command line (hf) and Python library (huggingface_hub), with any model format, so they find the model without downloading it.',
      },
      {
        name: 'MLX tools and llama.cpp',
        text: 'Read the same cache, so an MLX or GGUF model is shared with the other apps.',
      },
    ],
  },
  cli: {
    heading: 'Most of what the app does also works in Terminal',
    paragraphs: [
      'The dedupd command is the same program the app runs, and dedupd shell-command install lets you type dedupd in any Terminal window. The commands that remove files (deactivate, archive, delete, forget and gc) list their effect first and act only with --apply.',
      'dedupd docs describes every command as a skill for a language model such as Claude Code. It is made from the commands themselves, so it matches the version you run.',
    ],
    commands: [
      { cmd: 'dedupd pull org/repo:Q4_K_M --for ollama,bionic', explains: 'Downloads one size and quality setting (Q4_K_M) once and activates it in both apps.' },
      { cmd: 'dedupd apps org/repo', explains: 'Says which apps can run a stored model, and why not.' },
      { cmd: 'dedupd archive org/repo', explains: 'Lists what archiving would do. Add --apply to do it.' },
      { cmd: 'dedupd docs --install', explains: 'Writes the skill for Claude Code into its skills folder.' },
    ],
  },
  status: {
    heading: 'What dedupd needs and what it does not do yet',
    paragraphs: [
      'dedupd shares files by cloning and never falls back to a plain copy. An app whose folder is on a disk without a dedupd store is not given the model, and dedupd says why. It does not convert formats, so the GGUF and MLX editions of one model are two downloads.',
      "Some parts are untested. The MLX method for Ollama was tried only with Ollama 0.40.16 and relies on behaviour Ollama does not document. Reading Hugging Face's scan is tested only against recorded test answers.",
    ],
    requirements: [
      'macOS 26 on a Mac with Apple silicon',
      'Model folders on APFS disks, with a store on each disk that holds an app’s models',
      'Ollama, to use MLX models there',
      'ClamAV that you install yourself, only if you want virus scanning',
    ],
    planned:
      'ModelScope as a second source (the Ollama library may follow), and the background service and command line for Linux. Today Hugging Face is the only source.',
  },
  cta: {
    heading: 'Keep one copy of each model',
    text: 'Download dedupd and, once its background service is installed, it adopts the models your apps already hold, without changing their files and without a new download.',
    button: 'Download for macOS',
  },
}
