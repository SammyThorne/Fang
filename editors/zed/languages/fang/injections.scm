; Markup is an f-string that starts with a tag. All of its text is one HTML document; the holes stay
; code.
((fstring
  [(string_content) @injection.content (interpolation) (escape_sequence)]+) @_markup
  (#match? @_markup "^f['\"]+\\s*<")
  (#set! injection.language "html"))

; `css"""..."""`. Viper's grammar does not know the prefix, and skips it as an error.
((const_declaration
  value: (string (string_content) @injection.content)) @_const
  (#match? @_const "=\\s*css\"\"\"")
  (#set! injection.language "css"))
