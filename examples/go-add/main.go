package main

import "fmt"

func add(a, b int) int {
	result := a + b
	return result
}

func main() {
	a := 17
	b := 25
	sum := add(a, b)
	fmt.Printf("%d + %d = %d\n", a, b, sum)
}
