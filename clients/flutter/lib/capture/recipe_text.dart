import '../connection/nextcloud.dart';

/// Deterministic reading of pasted, typed or dictated recipe text (F42 AC2), the Dart twin of
/// `clients/nextcloud/src/recipe-text.ts`. Both must produce exactly the results in
/// `tests/recipe-text/vectors.json`. Nothing is guessed: an amount that is not an exact decimal
/// and a name without exactly one exact catalogue match stay unresolved with their original line.
typedef TextIngredient = ({
  String raw,
  String? amount,
  String? unit,
  String name,
});
typedef TextRecipe = ({
  String title,
  int? servings,
  List<TextIngredient> ingredients,
  List<String> steps,
});

const _units = {
  'g': 'g',
  'gr': 'g',
  'gramm': 'g',
  'gram': 'g',
  'grams': 'g',
  'kg': 'kg',
  'kilo': 'kg',
  'kilogramm': 'kg',
  'ml': 'ml',
  'milliliter': 'ml',
  'l': 'l',
  'liter': 'l',
  'litre': 'l',
  'tl': 'tsp',
  'teeloffel': 'tsp',
  'tsp': 'tsp',
  'teaspoon': 'tsp',
  'teaspoons': 'tsp',
  'el': 'tbsp',
  'essloffel': 'tbsp',
  'tbsp': 'tbsp',
  'tablespoon': 'tbsp',
  'tablespoons': 'tbsp',
  'stuck': 'piece',
  'stk': 'piece',
  'piece': 'piece',
  'pieces': 'piece',
};
const _glyphs = {'½': '1/2', '¼': '1/4', '¾': '3/4', '⅛': '1/8'};

// Dart has no Unicode normalisation. These are the Latin letters whose canonical decomposition
// is a base letter plus marks; any other letter is compared as written, which can only make a
// match stricter.
const _marked = {
  'a': 'àáâãäåāăą',
  'c': 'çćĉċč',
  'd': 'ď',
  'e': 'èéêëēĕėęě',
  'g': 'ĝğġģ',
  'h': 'ĥ',
  'i': 'ìíîïĩīĭį',
  'j': 'ĵ',
  'k': 'ķ',
  'l': 'ĺļľ',
  'n': 'ñńņň',
  'o': 'òóôõöōŏő',
  'r': 'ŕŗř',
  's': 'śŝşš',
  't': 'ţť',
  'u': 'ùúûüũūŭůűų',
  'w': 'ŵ',
  'y': 'ýÿŷ',
  'z': 'źżž',
};
final Map<String, String> _base = {
  for (final entry in _marked.entries)
    for (final letter in entry.value.split('')) letter: entry.key,
};
final _combining = RegExp('[̀-ͯ]');
String _unmarked(String value) => value
    .toLowerCase()
    .replaceAll(_combining, '')
    .split('')
    .map((letter) => _base[letter] ?? letter)
    .join();

/// Compound spellings compare equal ("Kidney-Bohnen", "kidney bohnen"); identities are not merged.
String foldSearch(String value) =>
    _unmarked(value).replaceAll(RegExp(r'[\s-]+'), '');

final _mixed = RegExp(r'^(?:(\d+)\s+)?(\d+)\s*/\s*(\d+)$');
final _decimal = RegExp(r'^(\d+)(?:([.,])(\d+))?$');
final _million = BigInt.from(1000000);

/// Exact decimal with at most six fractional digits, or null when the text is ambiguous.
String? exactAmount(String text, String language) {
  final mixed = _mixed.firstMatch(text);
  if (mixed != null) {
    final whole = BigInt.parse(mixed[1] ?? '0'),
        top = BigInt.parse(mixed[2]!),
        bottom = BigInt.parse(mixed[3]!);
    if (bottom == BigInt.zero) return null;
    final scaled = (whole * bottom + top) * _million;
    if (scaled % bottom != BigInt.zero) return null;
    final micro = scaled ~/ bottom;
    if (micro <= BigInt.zero || micro > _million * BigInt.from(1000000000)) {
      return null;
    }
    final fraction = (micro % _million)
        .toString()
        .padLeft(6, '0')
        .replaceFirst(RegExp(r'0+$'), '');
    return '${micro ~/ _million}${fraction.isEmpty ? '' : '.$fraction'}';
  }
  final decimal = _decimal.firstMatch(text);
  if (decimal == null) return null;
  final separator = decimal[2], digits = decimal[3] ?? '';
  final native = language == 'de' ? ',' : '.';
  // "1.500" in German or "1,500" in English is a grouped thousand as often as a decimal.
  if (digits.length > 6 ||
      (separator != null && separator != native && digits.length == 3)) {
    return null;
  }
  final whole = decimal[1]!.replaceFirst(RegExp(r'^0+(?=\d)'), '');
  final micro =
      BigInt.parse(whole) * _million + BigInt.parse(digits.padRight(6, '0'));
  if (micro <= BigInt.zero || micro > _million * BigInt.from(1000000000)) {
    return null;
  }
  return '$whole${digits.isEmpty ? '' : '.$digits'}';
}

final _quantity = RegExp(
  r'^(\d+\s+\d+\s*/\s*\d+|\d+\s*/\s*\d+|\d+(?:[.,]\d+)?)\s*([\p{L}]+\.?)?\s*(.*)$',
  unicode: true,
);
final _range = RegExp(r'^(?:[-–—]|bis\b|to\b)', caseSensitive: false);

TextIngredient parseIngredientLine(String raw, String language) {
  var text = raw.trim();
  for (final glyph in _glyphs.entries) {
    text = text.replaceFirstMapped(
      RegExp('(\\d)?\\s*${glyph.key}'),
      (m) => m[1] == null ? glyph.value : '${m[1]} ${glyph.value}',
    );
  }
  final match = _quantity.firstMatch(text);
  if (match == null) return (raw: raw, amount: null, unit: null, name: text);
  final word = match[2] ?? '';
  final unit = _units[_unmarked(word).replaceFirst(RegExp(r'\.$'), '')];
  final rest = (unit != null ? match[3] ?? '' : '$word ${match[3] ?? ''}')
      .trim();
  final name = rest.replaceFirst(
    RegExp(r'^(?:of|von)\s+', caseSensitive: false),
    '',
  );
  // A range such as "1-2 g" or "2 bis 3" is not one quantity.
  if (_range.hasMatch(rest) || name.isEmpty) {
    return (raw: raw, amount: null, unit: null, name: text);
  }
  return (
    raw: raw,
    amount: exactAmount(match[1]!, language),
    unit: unit ?? 'piece',
    name: name,
  );
}

final _ingredientHeading = RegExp(
  r'^(zutaten|ingredients)\s*:?$',
  caseSensitive: false,
);
final _stepHeading = RegExp(
  r"^(zubereitung|anleitung|schritte|so geht'?s|instructions|method|directions|preparation|steps)\s*:?$",
  caseSensitive: false,
);
final _servings = RegExp(
  r'^(?:(?:für|fuer|for|serves|ergibt|makes)\s+)?(\d{1,6})\s*(?:portion(?:en)?|personen?|servings?|people)\s*:?$',
  caseSensitive: false,
);
final _bullet = RegExp(r'^(?:[-•*·]\s+|\d{1,2}[.)]\s+)');

/// One non-blank line of recipe text with its list marker removed and the part it belongs to:
/// `heading`, `servings`, `title`, `ingredients` or `steps`.
typedef TextLine = ({String line, String role});

/// The line-by-line reading that [parseRecipeText] is built on; a photo's recognised text is
/// pre-assigned with it before the cook corrects the assignment.
List<TextLine> readLines(String text) {
  final result = <TextLine>[];
  var mode = 'open', servings = false, title = false, content = false;
  for (final original in text.split(RegExp(r'\r?\n'))) {
    final trimmed = original.trim();
    final bullet = trimmed.replaceFirst(_bullet, '');
    final numbered = bullet != trimmed && RegExp(r'^\d').hasMatch(trimmed);
    final line = bullet.trim();
    if (line.isEmpty) continue;
    final String role;
    if (_ingredientHeading.hasMatch(line)) {
      role = 'heading';
      mode = 'ingredients';
    } else if (_stepHeading.hasMatch(line)) {
      role = 'heading';
      mode = 'steps';
    } else if (!servings && _servings.hasMatch(line)) {
      role = 'servings';
      servings = true;
    } else if (mode == 'steps' || numbered) {
      role = 'steps';
    } else if (mode == 'ingredients') {
      role = 'ingredients';
    } else if (RegExp(r'^[\d½¼¾⅛]').hasMatch(line) &&
        line.length <= 80 &&
        !RegExp(r'[.!?]$').hasMatch(line)) {
      role = 'ingredients';
    } else if (!title && !content) {
      role = 'title';
      title = true;
    } else {
      role = 'steps';
    }
    content = content || role == 'ingredients' || role == 'steps';
    result.add((line: line, role: role));
  }
  return result;
}

/// The count on a servings line such as "Für 4 Personen", or null.
int? readServings(String? line) {
  final count = int.tryParse(
    _servings.firstMatch(line?.trim() ?? '')?[1] ?? '',
  );
  return count == null || count < 1 ? null : count;
}

TextRecipe parseRecipeText(String text, String language) {
  var title = '';
  int? servings;
  final ingredients = <TextIngredient>[], steps = <String>[];
  for (final (:line, :role) in readLines(text)) {
    switch (role) {
      case 'servings':
        servings = readServings(line);
      case 'title':
        title = line.length > 200 ? line.substring(0, 200) : line;
      case 'ingredients':
        ingredients.add(parseIngredientLine(line, language));
      case 'steps':
        steps.add(line);
    }
  }
  return (
    title: title,
    servings: servings,
    ingredients: ingredients,
    steps: steps,
  );
}

/// Only exactly one exact name or alias identifies an ingredient; nothing similar is substituted.
String? matchIngredient(String name, List<Json> ingredients) {
  for (final text in [name, name.split(RegExp('[,(]')).first]) {
    final wanted = foldSearch(text);
    if (wanted.isEmpty) continue;
    final matches = ingredients.where((item) {
      if (item['archived'] == true) return false;
      final translations = (item['translations'] as Map?)?.values ?? const [];
      return [
        item['name'],
        ...item['aliases'] as List? ?? const [],
        for (final translation in translations) ...[
          (translation as Map)['name'],
          ...translation['aliases'] as List? ?? const [],
        ],
      ].whereType<String>().any((candidate) => foldSearch(candidate) == wanted);
    }).toList();
    if (matches.length == 1) return matches.single['id'] as String;
    if (matches.isNotEmpty) return null;
  }
  return null;
}

/// What the recipe editor receives from the Add-recipe assistant: the household's own recipe
/// with the identified lines filled in, and every original ingredient line for review.
class TextSeed {
  TextSeed(TextRecipe read, List<Json> catalogue, String language)
    : source = read.ingredients,
      recipe = {
        'title': read.title,
        'language': language,
        'author': '',
        'servings': read.servings,
        'parts': <Json>[],
        'lines': [
          for (final (i, line) in read.ingredients.indexed)
            if (matchIngredient(line.name, catalogue) case final String id)
              {
                'id': 'line-text-$i',
                'ingredient_id': id,
                'quantity': {
                  'amount': line.amount ?? '',
                  'unit': line.unit ?? 'g',
                },
              },
        ],
        'steps': [
          for (final step in read.steps)
            {
              'instruction': step,
              'active_seconds': 0,
              'passive_seconds': 0,
              'ingredient_line_ids': <String>[],
              'prepared_parts': <String>[],
            },
        ],
        'preparation': 'as_recorded',
      };
  final List<TextIngredient> source;
  final Json recipe;
}
