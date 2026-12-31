#include "letter_fonts.h"

static const unsigned char kRegular[] = {
#embed "assets/Letters-Regular.ttf"
};
static const unsigned char kSemibold[] = {
#embed "assets/Letters-Semibold.ttf"
};
static const unsigned char kBold[] = {
#embed "assets/Letters-Bold.ttf"
};
static const unsigned char kHeavy[] = {
#embed "assets/Letters-Heavy.ttf"
};
static const unsigned char kBlack[] = {
#embed "assets/Letters-Black.ttf"
};

const unsigned char* const kz_letter_fonts[kLetterFonts] = { kRegular, kSemibold, kBold, kHeavy, kBlack };
