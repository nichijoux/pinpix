package main

import (
	"log"

	"pinpix/internal/app"
	_ "pinpix/locales"
)

func main() {
	application := app.New()
	if err := application.Run(); err != nil {
		log.Fatal(err)
	}
}
