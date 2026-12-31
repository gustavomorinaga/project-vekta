/* The fonts of the letters the game's own lack (letters.h), built into the program (assets/Letters-*.ttf: Lato,
 * reduced by tools/letters_font.py, SIL OFL 1.1, licenses/Lato-OFL.txt). */
#pragma once

inline constexpr int kLetterFonts = 5;
extern const unsigned char* const kz_letter_fonts[kLetterFonts];   /* Regular, Semibold, Bold, Heavy, Black */
