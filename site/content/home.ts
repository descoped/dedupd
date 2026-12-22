import type { Home } from './home-types'

// The landing page's words. Every statement was checked against the code;
// change one only after checking it again.
export const home: Home = {
  hero: {
    title: 'Shared model storage for local AI on macOS',
    lead: 'dedupd downloads each model from Hugging Face once and places it in Ollama, LM Studio and the Hugging Face cache as APFS clones. The apps share one set of weights on disk.',
    primary: 'Download for macOS',
    secondary: 'How it works',
    note: 'Free and open source. Requires macOS 26 on Apple silicon.',
  },
  save: {
    heading: 'Deduplicated storage with APFS clones',
    paragraphs: [
      'Ollama, LM Studio and the Hugging Face cache each store models in their own directory. dedupd keeps every file once in a content-addressed store and creates a clone in each app’s directory. A clone is a regular file that shares its data blocks with the original.',
    ],
    steps: [
      { heading: 'Select a model', text: 'Search Hugging Face in the app, or paste a repository name or URL.' },
      {
        heading: 'Download and verify',
        text: 'dedupd downloads each file once and verifies its checksum. Models already on the Mac are adopted into the store.',
      },
      { heading: 'Activate in apps', text: 'dedupd creates the files each app expects. The apps need no configuration.' },
    ],
    example: {
      gb: 16,
      apps: ['Ollama', 'LM Studio', 'HF cache'],
      caption: 'Example: a 16 GB model used by three apps takes 48 GB as separate copies and 16 GB as clones.',
    },
  },
  security: {
    heading: 'Safety checks before and after download',
    paragraphs: [
      'Before downloading weights, dedupd inspects file names, GGUF and safetensors headers and chat templates, and reads Hugging Face’s scan status. After download, ClamAV scans scripts, pickle files, archives and executables if you have configured it.',
      'A forbidden finding, such as an executable or data appended after the tensors, stops the job and blocks the model from every app. An override requires your login password in the macOS app. A check without findings does not prove that a model is safe.',
    ],
    checks: [
      { title: 'Pre-download inspection', text: 'File names, headers, chat templates and Hugging Face’s scan status' },
      { title: 'Download', text: 'Checksum verification of every file' },
      { title: 'Post-download inspection', text: 'Stored files are inspected again, with a ClamAV scan if configured' },
      { title: 'Activation', text: 'Clones are created in the selected apps' },
    ],
    caption: 'A forbidden finding at either inspection stops the job before activation.',
    link: { label: 'Safety checks and their limits', href: '/safety/' },
  },
  fit: {
    heading: 'Memory fit for each model',
    paragraphs: [
      'dedupd compares the size of a model’s weights with the memory macOS makes available to the GPU. Each model is rated as fitting, tight or too large, with the apps that support its format and type.',
      'The rating is an estimate from file sizes and model metadata. dedupd does not load the model.',
    ],
  },
  keep: {
    heading: 'Local retention and archives',
    paragraphs: [
      'Downloaded models stay in the store until you remove them. When Hugging Face is unreachable or a public model has been removed, the local Hub and Ollama registry endpoints serve the stored copy. Models can be archived to another disk and restored later.',
      'Commands that remove files list them first and require confirmation. Activation does not overwrite model files an app already has. Duplicate copies are replaced only by clones with identical content.',
    ],
  },
}
