/** What a new user reads first, in the language of Windows. */
const ENGLISH = {
  allNotes: "All notes",
  back: "Back",
  welcome:
    "Just start typing. Everything is saved by itself.\n\n" +
    "Notes about the same thing are put in a group for you. Press All notes, at the top left, to see them.",
  examples: "The examples show how your notes get grouped.",
  removeExamples: "Remove examples",
  noGroups: "Once three notes are about the same thing, they become a group here.",
};

const TURKISH: typeof ENGLISH = {
  allNotes: "Tüm notlar",
  back: "Geri",
  welcome:
    "Yazmaya başlayın. Her şey kendiliğinden kaydedilir.\n\n" +
    "Aynı konudaki notlar sizin için gruplanır. Görmek için sol üstteki Tüm notlar düğmesine basın.",
  examples: "Örnekler, notlarınızın nasıl gruplandığını gösterir.",
  removeExamples: "Örnekleri kaldır",
  noGroups: "Aynı konuda üç not olunca burada bir grup oluştururlar.",
};

export const words = /^tr\b/i.test(navigator.language) ? TURKISH : ENGLISH;
